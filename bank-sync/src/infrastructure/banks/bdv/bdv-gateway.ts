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
//        The bank often answers that query with HTTP 200 and no movements (seen
//        2026-12-24): the dialog closes with an error or stays without a table.
//        Opening it again in the same session is enough.
//
// Every request outside the bank's hosts is blocked, and so is the bank's own
// obfuscated loader that injects a third-party script (bdv81mjs).

import { chromium, errors, type BrowserContext, type Locator, type Page, type Response } from 'playwright';

import { launchWithin } from '../../../application/abortable.ts';
import { safePageUrl } from '../../../application/page-url.ts';
import type { BankGateway } from '../../../application/ports.ts';
import { SyncError } from '../../../domain/errors.ts';
import type { ExportRequest } from '../../../domain/export-request.ts';
import type { StatementFile } from '../../../domain/statement.ts';
import type { BrowserProfiles } from '../../browser/browser-profiles.ts';
import { accountRowIndex, BDV_FORMAT, type BdvRow, isBankRequest, paginatorTotal, toTsv, TSV_HEADER } from './bdv-format.ts';
import { collectUntil, loadWithRetries, type Pager } from './bdv-pages.ts';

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
const MOVEMENTS_QUERY = /\/queryLastMovements(\?|$)/;
/** Rows show at once after a good answer; past this the answer had none. */
const RENDER_GRACE_MS = 3_000;
/** Pauses before opening the movements again; with the login they fit the export deadline. */
const REOPEN_DELAYS_MS = [5_000, 10_000, 15_000];
const PAGE_SIZE = '50';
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

/** The bank's snack bar text, without its button. */
async function snackBarMessage(page: Page): Promise<string | undefined> {
	const text = await page.locator('simple-snack-bar').last().innerText({ timeout: 500 }).catch(() => '');
	return text.replace(/\s+/g, ' ').replace(/\s*Aceptar\s*$/i, '').trim() || undefined;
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

/** What the password dialog says besides its own title, labels and buttons (the bank's error). */
async function passwordDialogMessage(page: Page): Promise<string | undefined> {
	const dialog = page.locator(PASSWORD_DIALOG).filter({ visible: true }).last();
	if ((await dialog.count()) === 0) {
		return undefined;
	}
	const text = (await dialog.innerText().catch(() => ''))
		.replace(/Introduce tu contraseña|visibility(_off)?|Contraseña|Continuar|Cancelar/gi, ' ')
		.replace(/\s+/g, ' ')
		.trim();
	return text === '' ? undefined : text;
}

/**
 * Username, then password, each submitted exactly once: retrying a rejected
 * password could get the bank user locked out.
 */
async function login(page: Page, request: ExportRequest, options: BdvGatewayOptions): Promise<void> {
	const { log, stepTimeoutMs } = options;
	await page.goto(BASE);
	const username = page.locator(USERNAME).filter({ visible: true }).first();
	await username.waitFor({ state: 'visible' });

	log('login: username step');
	await username.fill(request.credentials.username);
	await page.getByRole('button', { name: 'Entrar' }).filter({ visible: true }).first().click();
	const password = page.locator(PASSWORD).filter({ visible: true }).last();
	await Promise.race([
		password.waitFor({ state: 'visible', timeout: stepTimeoutMs }),
		page.locator(MESSAGES).first().waitFor({ state: 'visible', timeout: stepTimeoutMs })
	]).catch(() => undefined);
	if (!(await isVisible(password))) {
		const message = await visibleMessage(page);
		if (message) {
			throw new SyncError('LOGIN_REJECTED', 'The bank rejected the username', message);
		}
		throw new SyncError('BANK_UNAVAILABLE', 'The password step did not appear', await describePage(page));
	}

	log('login: password step');
	await password.fill(request.credentials.password);
	await page.locator(PASSWORD_DIALOG).filter({ visible: true }).last().getByRole('button', { name: 'Continuar' }).click();
	const signedIn = await page
		.waitForURL(HOME_URL, { timeout: stepTimeoutMs })
		.then(() => true)
		.catch(() => false);
	if (signedIn) {
		log('login: signed in');
		return;
	}
	const message = (await visibleMessage(page)) ?? (await passwordDialogMessage(page));
	if (message) {
		throw new SyncError('LOGIN_REJECTED', 'The bank rejected the login', message);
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

/** What the dialog ends up showing; undefined when the bank answered without movements. */
async function movementsShown(page: Page, dialog: Locator, answeredAt: () => number | undefined, timeoutMs: number): Promise<true | undefined> {
	const deadline = Date.now() + timeoutMs;
	while (Date.now() < deadline) {
		// "No hay Movimientos" also shows elsewhere on the home page: only the dialog's counts.
		if ((await isVisible(dialog.locator('mat-row'))) || (await isVisible(dialog.getByText(NO_MOVEMENTS)))) {
			return true;
		}
		const answered = answeredAt();
		if (answered !== undefined && (Date.now() - answered > RENDER_GRACE_MS || (await dialog.count()) === 0)) {
			return undefined;
		}
		await page.waitForTimeout(200);
	}
	throw new SyncError('BANK_UNAVAILABLE', 'The bank did not answer the movements query', 'queryLastMovements: no answer');
}

/** Opens the account's movements, again in the same session when the bank answers without them. */
export async function openMovements(
	page: Page,
	request: ExportRequest,
	options: Pick<BdvGatewayOptions, 'stepTimeoutMs' | 'log'>,
	delaysMs: readonly number[] = REOPEN_DELAYS_MS
): Promise<Locator> {
	const { log, stepTimeoutMs } = options;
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
	const dialog = page.locator(MOVEMENTS_DIALOG);
	let answered: number | undefined;
	// An expired token answers 401 first and the app repeats the query: only a 2xx is an answer.
	const onResponse = (response: Response): void => {
		if (MOVEMENTS_QUERY.test(response.url()) && response.ok()) {
			answered = Date.now();
		}
	};
	let bankMessage: string | undefined;
	page.on('response', onResponse);
	try {
		const shown = await loadWithRetries(
			async (attempt) => {
				if ((await dialog.count()) > 0) {
					await dialog.getByRole('button', { name: 'Regresar' }).click();
					await dialog.waitFor({ state: 'detached' });
				}
				answered = undefined;
				await rows.nth(index).locator('mat-icon', { hasText: 'subject' }).click();
				await dialog.waitFor({ state: 'visible' });
				log('movements: dialog open');
				const loaded = await movementsShown(page, dialog, () => answered, stepTimeoutMs);
				if (!loaded) {
					bankMessage = (await snackBarMessage(page)) ?? bankMessage;
					log(`movements: the bank answered without movements (try ${attempt} of ${delaysMs.length + 1})`);
				}
				return loaded;
			},
			delaysMs,
			(ms) => page.waitForTimeout(ms)
		);
		if (!shown) {
			throw new SyncError(
				'BANK_UNAVAILABLE',
				'The bank answered without movements',
				bankMessage ?? 'queryLastMovements: answer without movements'
			);
		}
		return dialog;
	} finally {
		page.off('response', onResponse);
	}
}

/**
 * Rows read by header position, not by column class: the cells are found
 * under the header whose text is each of TSV_HEADER (accents and case ignored).
 */
async function readRows(dialog: Locator): Promise<BdvRow[]> {
	const result = await dialog.evaluate((root, wanted) => {
		const normalize = (value: string): string =>
			value.normalize('NFD').replace(/\p{Diacritic}/gu, '').replace(/\s+/g, ' ').trim().toLowerCase();
		const headers = [...root.querySelectorAll('mat-header-row mat-header-cell')].map((cell) =>
			normalize(cell.textContent ?? '')
		);
		const positions = wanted.map((name) => headers.findIndex((header) => header.startsWith(normalize(name))));
		if (positions.some((position) => position < 0)) {
			return { headers, rows: [] as string[][] };
		}
		const rows = [...root.querySelectorAll('mat-row')].map((row) => {
			const cells = [...row.querySelectorAll('mat-cell')];
			return positions.map((position) => (cells[position]?.textContent ?? '').replace(/\s+/g, ' ').trim());
		});
		return { headers: null, rows };
	}, TSV_HEADER);
	if (result.headers) {
		throw new SyncError('BANK_UNAVAILABLE', 'The movements table changed its columns', result.headers.join(' | '));
	}
	return result.rows.map(([date, reference, description, indicator, amount, balance]) => ({
		date,
		reference,
		description,
		indicator,
		amount,
		balance
	}));
}

/** Empty cells per column (names and counts only), to diagnose a changed table without its values. */
function emptyCells(rows: BdvRow[]): string {
	const columns = Object.keys(rows[0] ?? {}) as (keyof BdvRow)[];
	const empty = columns
		.map((column) => [column, rows.filter((row) => row[column] === '').length] as const)
		.filter(([, count]) => count > 0);
	return empty.map(([column, count]) => `${column}=${count}`).join(',');
}

/** Every row of the last-movements table, across pages, in the order shown (newest first). */
/** The dialog's paginated table, driven through its Material paginator. */
function domPager(page: Page, dialog: Locator): Pager {
	const paginator = dialog.locator('mat-paginator');
	const label = paginator.locator('.mat-paginator-range-label');
	const nextButton = paginator.locator('button.mat-paginator-navigation-next');
	return {
		current: () => readRows(dialog),
		async hasMore() {
			return (await isVisible(nextButton)) && !(await nextButton.isDisabled());
		},
		async enlarge() {
			const total = paginatorTotal(await label.innerText().catch(() => ''));
			if (total !== undefined && (await isVisible(paginator.locator('mat-select')))) {
				await paginator.locator('mat-select').click();
				await page.locator('mat-option', { hasText: PAGE_SIZE }).click();
				await page.waitForFunction(
					({ selector, count }) => document.querySelectorAll(selector).length === count,
					{ selector: `${MOVEMENTS_DIALOG} mat-row`, count: Math.min(Number(PAGE_SIZE), total) }
				);
			}
			return readRows(dialog);
		},
		async next() {
			if (!(await this.hasMore())) {
				return undefined;
			}
			const before = await label.innerText();
			await nextButton.click();
			await page.waitForFunction(
				({ selector, previous }) => document.querySelector(selector)?.textContent?.trim() !== previous.trim(),
				{ selector: `${MOVEMENTS_DIALOG} .mat-paginator-range-label`, previous: before }
			);
			return readRows(dialog);
		}
	};
}

/**
 * Rows of the last-movements table in the order shown (newest first): up to
 * the page holding `lastReference` when given and found, otherwise every row.
 */
async function collectMovements(page: Page, dialog: Locator, lastReference: string | undefined, log: Log): Promise<BdvRow[]> {
	if ((await dialog.locator('mat-row').count()) === 0) {
		log('movements: none');
		return [];
	}
	const total = paginatorTotal(
		await dialog.locator('mat-paginator .mat-paginator-range-label').innerText().catch(() => '')
	);
	const { rows, reachedEnd } = await collectUntil(domPager(page, dialog), lastReference, MAX_PAGES);
	if (reachedEnd && total !== undefined && rows.length !== total) {
		throw new SyncError('EXPORT_FAILED', 'The movements table did not yield every row', `${rows.length} of ${total}`);
	}
	const empty = emptyCells(rows);
	const stop = lastReference === undefined ? 'no last reference' : reachedEnd ? 'last reference not found' : 'stopped at the last reference';
	log(`movements: ${rows.length} of ${total ?? '?'} rows, ${stop}${empty ? `, empty cells ${empty}` : ''}`);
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
	 * the query. Reading stops at the page holding `lastReference` (the
	 * newest movement the backend has); without it, or when it is not listed,
	 * every row is read. The backend's fingerprints drop what it already has.
	 */
	async exportMovements(request: ExportRequest, signal: AbortSignal): Promise<StatementFile> {
		const { profiles, headless, stepTimeoutMs, log } = this.#options;
		signal.throwIfAborted();
		const profileDir = await launchWithin(
			() => profiles.prepare(this.bank, request.credentials.username),
			signal,
			async () => undefined
		);
		const context = await launchWithin(
			() =>
				chromium.launchPersistentContext(profileDir, {
					// Full Chromium in new headless mode, as for the other banks.
					channel: 'chromium',
					headless,
					locale: 'es-VE',
					timezoneId: 'America/Caracas',
					// Routes do not see service-worker requests; the app registers one.
					serviceWorkers: 'block'
				}),
			signal,
			async (late) => {
				// Launched after the deadline: close it and drop the session state it wrote.
				await late.close().catch(() => undefined);
				await profiles.scrub(profileDir).catch(() => undefined);
			}
		);
		// An abort (deadline, caller gone or process shutdown) closes the context WITHOUT logging out of
		// the bank: the `finally` below skips the logout when the signal is aborted (decision D8).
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
			const dialog = await openMovements(page, request, this.#options);
			const rows = await collectMovements(page, dialog, request.lastReference, log);
			return {
				format: BDV_FORMAT,
				fileName: `bdv-ultimos-movimientos-${request.accountSuffix}-${today()}.tsv`,
				text: toTsv(rows)
			};
		} catch (error) {
			if (error instanceof errors.TimeoutError && !signal.aborted) {
				throw new SyncError('BANK_UNAVAILABLE', 'The bank site did not respond as expected', safePageUrl(page?.url()));
			}
			if (!signal.aborted && !(error instanceof SyncError) && page?.isClosed()) {
				throw new SyncError('BANK_UNAVAILABLE', 'The bank site closed the browser window', signedIn ? 'after login' : 'during login');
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
