// BDVenlínea adapter. The site is an Angular Material SPA whose API payloads
// are encrypted client-side, so a real Chromium drives the UI and the rows are
// read from the DOM. Mapped 2026-11-27 (see odd/tasks/bdv-bank-sync.md).
//
// Login: input[formcontrolname=username] + "Entrar" -> dialog "Introduce tu
//        contraseña" with input[formcontrolname=password] + "Continuar"
//        -> /main/posicionconsolidada. The dialog can stay open over the home
//        page after a successful login; a reload clears it.
// Movements: the account's row in table.table-saldo-cuenta, mat-icon
//        "subject" -> dialog app-modal-movimientos-cuentas with a paginated
//        mat-table of the account's last movements (no date range exists).
//
// Every request outside the bank's hosts is blocked, and so is the bank's own
// obfuscated loader that injects a third-party script (bdv81mjs).

import { chromium, errors, type BrowserContext, type Locator, type Page } from 'playwright';

import type { BankGateway } from '../../../application/ports.ts';
import { SyncError } from '../../../domain/errors.ts';
import type { ExportRequest } from '../../../domain/export-request.ts';
import type { StatementFile } from '../../../domain/statement.ts';
import type { BrowserProfiles } from '../../browser/browser-profiles.ts';
import { accountRowIndex, BDV_FORMAT, type BdvRow, isBankRequest, paginatorTotal, toTsv } from './bdv-format.ts';

const BASE = 'https://bdvenlinea.banvenez.com';
const HOME_URL = /\/main\/posicionconsolidada/;
const LOGOFF_URL = /\/logoff/;
const USERNAME = 'input[formcontrolname="username"]';
const PASSWORD = 'input[formcontrolname="password"]';
const PASSWORD_DIALOG = 'mat-dialog-container:has(input[formcontrolname="password"])';
const ACCOUNTS_TABLE = 'app-saldoscuenta table.table-saldo-cuenta';
const MOVEMENTS_DIALOG = 'app-modal-movimientos-cuentas';
/** Bank messages: Material errors, snack bars and dialogs that are not the password one. */
const MESSAGES = 'mat-error, simple-snack-bar, .mat-snack-bar-container, mat-dialog-container:not(:has(input))';
const NO_MOVEMENTS = /No hay movimientos/i;
const PAGE_SIZE = '50';
const MAX_LOGIN_STEPS = 6;
const MAX_PAGES = 20;

export interface BdvGatewayOptions {
	profiles: BrowserProfiles;
	headless: boolean;
	stepTimeoutMs: number;
	/** Progress messages; never receives credentials or statement contents. */
	log: (message: string) => void;
}

type Log = BdvGatewayOptions['log'];

async function isVisible(locator: Locator): Promise<boolean> {
	return locator.first().isVisible().catch(() => false);
}

async function visibleMessage(page: Page): Promise<string | undefined> {
	const box = page.locator(MESSAGES).filter({ visible: true }).first();
	if ((await box.count()) === 0) {
		return undefined;
	}
	const text = (await box.innerText().catch(() => '')).replace(/\s+/g, ' ').trim();
	return text === '' ? undefined : text;
}

/** Structure of the visible form controls (types and form control names; never values). */
async function describePage(page: Page): Promise<string> {
	const fields = await page
		.locator('input, mat-select')
		.evaluateAll((nodes) =>
			nodes
				.filter((node) => (node as HTMLElement).offsetParent !== null)
				.map((node) => `${node.getAttribute('formcontrolname') ?? node.tagName.toLowerCase()}[${(node as HTMLInputElement).type ?? ''}]`)
		)
		.catch(() => []);
	return `url=${new URL(page.url()).pathname} fields=${fields.join(',')}`;
}

/** Each step is detected by what is on screen instead of assuming a fixed order. */
async function login(page: Page, request: ExportRequest, options: BdvGatewayOptions): Promise<void> {
	const { log, stepTimeoutMs } = options;
	await page.goto(BASE);
	await page.locator(USERNAME).waitFor({ state: 'visible' });

	for (let step = 0; step < MAX_LOGIN_STEPS; step++) {
		if (HOME_URL.test(page.url())) {
			log('login: signed in');
			return;
		}
		const message = await visibleMessage(page);
		if (message) {
			throw new SyncError('LOGIN_REJECTED', 'The bank rejected the login', message);
		}
		if (await isVisible(page.locator(PASSWORD))) {
			log('login: password step');
			await page.locator(PASSWORD).fill(request.credentials.password);
			await page.locator(PASSWORD_DIALOG).getByRole('button', { name: 'Continuar' }).click();
			await page.waitForURL(HOME_URL, { timeout: stepTimeoutMs }).catch(() => undefined);
		} else if (await isVisible(page.locator(USERNAME))) {
			log('login: username step');
			await page.locator(USERNAME).fill(request.credentials.username);
			await page.getByRole('button', { name: 'Entrar' }).click();
			await Promise.race([
				page.locator(PASSWORD).waitFor({ state: 'visible', timeout: stepTimeoutMs }),
				page.locator(MESSAGES).first().waitFor({ state: 'visible', timeout: stepTimeoutMs })
			]).catch(() => undefined);
		} else {
			await page.waitForTimeout(1_000);
		}
	}
	throw new SyncError('BANK_UNAVAILABLE', 'Login did not reach the home page', await describePage(page));
}

/** The password dialog sometimes stays open over the home page and blocks it. */
async function clearLeftoverDialog(page: Page, log: Log): Promise<void> {
	await page.locator(ACCOUNTS_TABLE).first().waitFor({ state: 'visible' }).catch(() => undefined);
	if (await isVisible(page.locator(PASSWORD_DIALOG))) {
		log('home: password dialog left open, reloading');
		await page.reload();
		await page.waitForURL(HOME_URL);
	}
	await page.locator(ACCOUNTS_TABLE).first().waitFor({ state: 'visible' });
}

async function openMovements(page: Page, request: ExportRequest, log: Log): Promise<Locator> {
	const rows = page.locator(`${ACCOUNTS_TABLE} tbody tr`);
	const accounts = await rows.evaluateAll((nodes) =>
		nodes.map((row) => (row as HTMLTableRowElement).cells[1]?.textContent?.trim() ?? '')
	);
	const index = accountRowIndex(accounts, request.accountSuffix);
	if (index === undefined) {
		throw new SyncError(
			'ACCOUNT_NOT_FOUND',
			`No single account ends with ${request.accountSuffix}`,
			accounts.filter(Boolean).join(' | ')
		);
	}
	await rows.nth(index).locator('mat-icon', { hasText: 'subject' }).click();
	const dialog = page.locator(MOVEMENTS_DIALOG);
	await dialog.waitFor({ state: 'visible' });
	log('movements: dialog open');
	return dialog;
}

async function readRows(dialog: Locator): Promise<BdvRow[]> {
	return dialog.locator('mat-row').evaluateAll((nodes) =>
		nodes.map((row) => {
			const text = (column: string): string =>
				row.querySelector(`.cdk-column-${column}`)?.textContent?.replace(/\s+/g, ' ').trim() ?? '';
			return {
				date: text('fecha'),
				reference: text('referencia'),
				description: text('descripcion'),
				indicator: text('indicador'),
				amount: text('importe'),
				balance: text('saldo')
			};
		})
	);
}

/** Every row of the last-movements table, across pages, in the order shown (newest first). */
async function collectMovements(page: Page, dialog: Locator, log: Log): Promise<BdvRow[]> {
	// "No hay Movimientos" also shows elsewhere on the home page: only the dialog's counts.
	await Promise.race([
		dialog.locator('mat-row').first().waitFor({ state: 'visible' }),
		dialog.getByText(NO_MOVEMENTS).first().waitFor({ state: 'visible' })
	]);
	if ((await dialog.locator('mat-row').count()) === 0) {
		log('movements: none');
		return [];
	}
	const paginator = dialog.locator('mat-paginator');
	const label = await paginator.locator('.mat-paginator-range-label').innerText().catch(() => '');
	const total = paginatorTotal(label);
	const shown = await dialog.locator('mat-row').count();
	if (total !== undefined && total > shown && (await isVisible(paginator.locator('mat-select')))) {
		await paginator.locator('mat-select').click();
		await page.locator('mat-option', { hasText: PAGE_SIZE }).click();
		const expected = Math.min(Number(PAGE_SIZE), total);
		await page.waitForFunction(
			({ selector, count }) => document.querySelectorAll(selector).length === count,
			{ selector: `${MOVEMENTS_DIALOG} mat-row`, count: expected }
		);
	}

	const rows: BdvRow[] = [];
	for (let pageNumber = 0; pageNumber < MAX_PAGES; pageNumber++) {
		rows.push(...(await readRows(dialog)));
		const next = paginator.locator('button.mat-paginator-navigation-next');
		if (!(await isVisible(next)) || (await next.isDisabled())) {
			break;
		}
		const before = await paginator.locator('.mat-paginator-range-label').innerText();
		await next.click();
		await page.waitForFunction(
			({ selector, previous }) => document.querySelector(selector)?.textContent?.trim() !== previous.trim(),
			{ selector: `${MOVEMENTS_DIALOG} .mat-paginator-range-label`, previous: before }
		);
	}
	if (total !== undefined && rows.length !== total) {
		throw new SyncError('EXPORT_FAILED', 'The movements table did not yield every row', `${rows.length} of ${total}`);
	}
	if (rows.some((row) => row.date === '' || row.amount === '')) {
		throw new SyncError('BANK_UNAVAILABLE', 'The movements table changed its columns', await describePage(page));
	}
	log(`movements: ${rows.length} rows`);
	return rows;
}

async function logout(page: Page, log: Log): Promise<void> {
	await page.keyboard.press('Escape').catch(() => undefined);
	const exit = page.getByRole('button', { name: 'Salir' }).first();
	await exit.click({ timeout: 5_000 });
	await page.waitForURL(LOGOFF_URL, { timeout: 10_000 });
	log('logout: done');
}

async function blockForeignRequests(context: BrowserContext, log: Log): Promise<void> {
	let blocked = 0;
	await context.route('**/*', (route) => {
		if (isBankRequest(route.request().url())) {
			return route.continue();
		}
		blocked++;
		if (blocked === 1) {
			log('network: blocking requests outside the bank');
		}
		return route.abort('blockedbyclient');
	});
}

function today(): string {
	const parts = new Intl.DateTimeFormat('en-CA', { timeZone: 'America/Caracas' }).format(new Date());
	return parts.replaceAll('-', '');
}

export class BdvGateway implements BankGateway {
	readonly bank = 'bdv';
	readonly #options: BdvGatewayOptions;

	constructor(options: BdvGatewayOptions) {
		this.#options = options;
	}

	/**
	 * BDVenlínea only offers the last movements, so `from`/`to` do not narrow
	 * the query: every listed row is returned and the backend's fingerprints
	 * drop the ones an earlier sync already stored.
	 */
	async exportMovements(request: ExportRequest, signal: AbortSignal): Promise<StatementFile> {
		const { profiles, headless, stepTimeoutMs, log } = this.#options;
		signal.throwIfAborted();
		const profileDir = await profiles.prepare(this.bank, request.credentials.username);
		const context = await chromium.launchPersistentContext(profileDir, {
			// Full Chromium in new headless mode, as for the other banks.
			channel: 'chromium',
			headless,
			locale: 'es-VE',
			timezoneId: 'America/Caracas',
			// Routes do not see service-worker requests; the app registers one.
			serviceWorkers: 'block'
		});
		const stop = (): void => {
			log('aborted: closing browser');
			context.close().catch(() => undefined);
		};
		signal.addEventListener('abort', stop, { once: true });
		let page: Page | undefined;
		let signedIn = false;
		try {
			await blockForeignRequests(context, log);
			signal.throwIfAborted();
			page = context.pages()[0] ?? (await context.newPage());
			page.setDefaultTimeout(stepTimeoutMs);
			await login(page, request, this.#options);
			signedIn = true;
			await clearLeftoverDialog(page, log);
			const dialog = await openMovements(page, request, log);
			const rows = await collectMovements(page, dialog, log);
			return {
				format: BDV_FORMAT,
				fileName: `bdv-ultimos-movimientos-${request.accountSuffix}-${today()}.tsv`,
				text: toTsv(rows)
			};
		} catch (error) {
			if (error instanceof errors.TimeoutError && !signal.aborted) {
				throw new SyncError('BANK_UNAVAILABLE', 'The bank site did not respond as expected', page?.url());
			}
			throw error;
		} finally {
			signal.removeEventListener('abort', stop);
			// The bank allows one session per user; leave it closed when the browser still can.
			if (signedIn && page && !signal.aborted) {
				await logout(page, log).catch(() => log('logout: failed'));
			}
			await context.close().catch(() => undefined);
			await profiles.scrub(profileDir).catch(() => undefined);
		}
	}
}
