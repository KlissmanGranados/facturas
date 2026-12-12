// Mercantil en Línea Personas adapter. The site is an Angular Material SPA
// whose API payloads are encrypted client-side, so a real Chromium drives the
// UI and rows are read from the DOM. Mapped 2026-12-04.
//
// Login (https://www30.mercantilbanco.com/login):
//   1. input#username + input#password + button.button-wrapper__btn-primary ("Iniciar")
//   2. /secure-access (only when the connection/device is unrecognized):
//      - 2 security questions (#question-1, #question-2 -> ng.form1.responses.0/1)
//      - "Equipo de uso personal" (label.radio-image[for="personal"]) -> /summary
// Summary (/summary):
//   - Account cards (div.summary-section-card); clicking the account label on the card
//     navigates directly to /account/account-detail
// Movements (/account/account-detail):
//   - Month selector (melp-movement-select mat-select, rolling 12 months)
//   - Lazy-loaded table (table[aria-label="operation table"], 30 rows per scroll
//     until "No posees más movimientos por cargar"), direction via
//     img.container-icon-currency[alt="deposit" | "withdrawal"].
//
// Third-party trackers (Analytics, Instana) are blocked via route filtering.

import { chromium, errors, type BrowserContext, type Locator, type Page } from 'playwright';

import { launchWithin } from '../../../application/abortable.ts';
import { safePageUrl } from '../../../application/page-url.ts';
import type { BankGateway } from '../../../application/ports.ts';
import { SyncError } from '../../../domain/errors.ts';
import type { ExportRequest } from '../../../domain/export-request.ts';
import { findAnswer } from '../../../domain/security-questions.ts';
import type { StatementFile } from '../../../domain/statement.ts';
import type { BrowserProfiles } from '../../browser/browser-profiles.ts';
import {
	accountOptionIndex,
	isBankRequest,
	isSyntheticSummaryRow,
	MERCANTIL_FORMAT,
	type MercantilRow,
	parseMercantilDate,
	type ResolvedMonthOption,
	resolveMonthOptions,
	toTsv
} from './mercantil-format.ts';

const BASE = 'https://www30.mercantilbanco.com';
const LOGIN_URL = `${BASE}/login`;
const SECURE_ACCESS_URL = /\/secure-access/i;
const SUMMARY_URL = /\/summary/i;
const DETAIL_URL = /\/account\/account-detail/i;
const LOGIN_PATH_URL = /\/login/i;

const USERNAME_INPUT = 'input#username';
const PASSWORD_INPUT = 'input#password';
const LOGIN_BUTTON = 'button.button-wrapper__btn-primary';

const QUESTION_LABELS = ['#question-1 label.question-content', '#question-2 label.question-content'];
const QUESTION_INPUTS = ['input[name="ng.form1.responses.0"]', 'input[name="ng.form1.responses.1"]'];
const PERSONAL_DEVICE_INPUT = 'input#personal';
const PERSONAL_DEVICE_LABEL = 'label.radio-image[for="personal"]';

const ACCOUNT_CARDS = 'div.summary-section-card';
const ACCOUNT_LABEL = 'p.summary-section-card-account-container__value';

const MONTH_SELECT = 'melp-movement-select mat-select';
const MONTH_HINT = 'melp-movement-select mat-hint';
const MONTH_OPTIONS = 'div[role="listbox"] mat-option';
const MOVEMENTS_TABLE = 'table[aria-label="operation table"]';
const MOVEMENT_ROWS = `${MOVEMENTS_TABLE} > tbody > tr.mat-mdc-row:not(.expanded-row)`;
const NO_MOVEMENTS_EMPTY = /No hay movimientos/i;

const LOADING_ACTIVE = 'melp-loading > *';
const MESSAGES =
	'melp-description .error-message-wrapper, melp-in-card-error, melp-alert-float .alert-wrapper, melp-system-error #system-error, melp-confirm #confirm-modal, .mat-mdc-snack-bar-container, simple-snack-bar';
const LOGOUT_ITEM = 'div.li:has(img[alt="Cerrar sesión"])';
const MENU_TOGGLE = 'img[alt="Menú Alternar"]';

const BATCH_SIZE = 30;
// Fuse against infinite scroll: reaching it while batches are still full fails the run.
const MAX_SCROLL_BATCHES = 50;
// A message box can flash before the SPA navigates; give the navigation this long before judging it.
const MESSAGE_GRACE_MS = 5_000;

export interface MercantilGatewayOptions {
	profiles: BrowserProfiles;
	headless: boolean;
	stepTimeoutMs: number;
	/** Progress messages; never receives credentials or statement contents. */
	log: (message: string) => void;
}

type Log = MercantilGatewayOptions['log'];

async function isVisible(locator: Locator): Promise<boolean> {
	return locator.first().isVisible().catch(() => false);
}

async function visibleMessage(page: Page): Promise<string | undefined> {
	const boxes = page.locator(MESSAGES).filter({ visible: true });
	const count = await boxes.count().catch(() => 0);
	for (let i = 0; i < count; i++) {
		const text = (await boxes.nth(i).innerText().catch(() => '')).replace(/\s+/g, ' ').trim();
		if (text !== '') {
			return text;
		}
	}
	return undefined;
}

/** Visible control structure (ids/names/types only; never values) to diagnose an unmapped screen. */
async function describePage(page: Page): Promise<string> {
	const fields = await page
		.locator('input, mat-select, button')
		.evaluateAll((nodes) =>
			nodes
				.filter((node) => (node as HTMLElement).offsetParent !== null)
				.map((node) => {
					const el = node as HTMLInputElement;
					return `${el.tagName.toLowerCase()}#${el.id || '-'}[name=${el.name || '-'}]`;
				})
		)
		.catch(() => []);
	return `url=${new URL(page.url()).pathname} fields=${fields.slice(0, 12).join(',')}`;
}

async function waitForLoading(page: Page, timeoutMs: number): Promise<void> {
	const active = page.locator(LOADING_ACTIVE).first();
	if (await isVisible(active)) {
		await active.waitFor({ state: 'hidden', timeout: timeoutMs }).catch(() => undefined);
	}
}

/** True when the page reaches one of the URLs within the grace period. */
async function navigatedWithinGrace(page: Page, urls: RegExp[]): Promise<boolean> {
	return page
		.waitForURL((url) => urls.some((pattern) => pattern.test(url.toString())), { timeout: MESSAGE_GRACE_MS })
		.then(() => true)
		.catch(() => false);
}

async function answerSecureAccess(page: Page, request: ExportRequest, options: MercantilGatewayOptions): Promise<void> {
	const { log, stepTimeoutMs } = options;
	log('login: secure-access step');
	await page.waitForFunction(
		(selectors) =>
			selectors.every((sel) => {
				const el = document.querySelector(sel);
				return el !== null && (el.textContent ?? '').trim() !== '';
			}),
		QUESTION_LABELS,
		{ timeout: stepTimeoutMs }
	);

	const texts = await Promise.all(
		QUESTION_LABELS.map((selector) =>
			page.locator(selector).first().innerText().then((value) => value.replace(/\s+/g, ' ').trim())
		)
	);
	const answers = texts.map((text) => findAnswer(text, request.credentials.securityAnswers));
	const missing = texts.flatMap((text, index) => (answers[index] ? [] : [text.slice(-160)]));
	if (missing.length > 0) {
		throw new SyncError(
			'SECURITY_QUESTION_UNKNOWN',
			'The bank asked security questions with no stored answer',
			missing.join(' || ')
		);
	}

	for (const [index, selector] of QUESTION_INPUTS.entries()) {
		await page.locator(selector).first().fill(answers[index] as string);
	}

	const enabled = await page
		.waitForFunction(
			(selector) => {
				const el = document.querySelector(selector) as HTMLInputElement | null;
				return el !== null && !el.disabled;
			},
			PERSONAL_DEVICE_INPUT,
			{ timeout: 3_000 }
		)
		.then(() => true)
		.catch(() => false);
	if (!enabled) {
		throw new SyncError('LOGIN_REJECTED', 'Security answers did not satisfy the bank form requirements');
	}
	await page.locator(PERSONAL_DEVICE_LABEL).first().click();

	const outcome = await Promise.race([
		page.waitForURL(SUMMARY_URL, { timeout: stepTimeoutMs }).then(() => 'summary' as const),
		page.locator(MESSAGES).filter({ visible: true }).first().waitFor({ state: 'visible', timeout: stepTimeoutMs }).then(() => 'message' as const)
	]).catch(() => 'timeout' as const);

	if (outcome === 'message') {
		await navigatedWithinGrace(page, [SUMMARY_URL]);
	}
	if (outcome === 'summary' || SUMMARY_URL.test(page.url())) {
		return;
	}
	const message = await visibleMessage(page);
	if (message) {
		throw new SyncError('LOGIN_REJECTED', 'The bank rejected the security answers', message);
	}
	throw new SyncError('BANK_UNAVAILABLE', 'Secure access did not reach the summary page', await describePage(page));
}

/**
 * Submits credentials at most once: retrying a rejected password risks locking
 * the user's online banking access.
 */
async function login(page: Page, request: ExportRequest, options: MercantilGatewayOptions): Promise<void> {
	const { log, stepTimeoutMs } = options;
	// Mercantil initializes AES masterKey + RSA keypair via /security/masterkey and
	// /sso/getkeyspair on /login boot; submitting before getkeyspair finishes sends
	// unencrypted JSON and triggers HTTP 401 ("El tiempo de tu sesión ha finalizado").
	const keysReady = page.waitForResponse(
		(response) =>
			response.url().includes('/sso/getkeyspair') &&
			response.request().method() === 'POST' &&
			response.status() === 200,
		{ timeout: stepTimeoutMs }
	);
	// Marked handled so a goto failure cannot leave keysReady as an unhandled rejection.
	keysReady.catch(() => undefined);
	await page.goto(LOGIN_URL);
	await Promise.all([
		keysReady,
		page.locator(USERNAME_INPUT).first().waitFor({ state: 'visible', timeout: stepTimeoutMs })
	]);
	await page.waitForTimeout(150);

	log('login: credentials step');
	await page.locator(USERNAME_INPUT).first().fill(request.credentials.username);
	await page.locator(PASSWORD_INPUT).first().fill(request.credentials.password);

	const submit = page.locator(LOGIN_BUTTON, { hasText: 'Iniciar' }).first();
	const enabled = await page
		.waitForFunction(
			() => {
				const btn = [...document.querySelectorAll('button.button-wrapper__btn-primary')].find((el) =>
					/iniciar/i.test(el.textContent ?? '')
				) as HTMLButtonElement | undefined;
				return btn !== undefined && !btn.disabled;
			},
			undefined,
			{ timeout: 3_000 }
		)
		.then(() => true)
		.catch(() => false);
	if (!enabled) {
		throw new SyncError('LOGIN_REJECTED', 'Credentials did not meet the bank form requirements');
	}
	await submit.click();

	const next = await Promise.race([
		page.waitForURL(SUMMARY_URL, { timeout: stepTimeoutMs }).then(() => 'summary' as const),
		page.waitForURL(SECURE_ACCESS_URL, { timeout: stepTimeoutMs }).then(() => 'secure-access' as const),
		page.locator(MESSAGES).filter({ visible: true }).first().waitFor({ state: 'visible', timeout: stepTimeoutMs }).then(() => 'message' as const)
	]).catch(() => 'timeout' as const);

	if (next === 'message') {
		await navigatedWithinGrace(page, [SUMMARY_URL, SECURE_ACCESS_URL]);
	}
	if (next === 'secure-access' || SECURE_ACCESS_URL.test(page.url())) {
		await answerSecureAccess(page, request, options);
	} else if (next !== 'summary' && !SUMMARY_URL.test(page.url())) {
		const message = await visibleMessage(page);
		if (message) {
			throw new SyncError('LOGIN_REJECTED', 'The bank rejected the login', message);
		}
		throw new SyncError('BANK_UNAVAILABLE', 'Login did not reach the summary page', await describePage(page));
	}

	log('login: signed in');
}

async function openAccountDetail(page: Page, request: ExportRequest, options: MercantilGatewayOptions): Promise<void> {
	const { log, stepTimeoutMs } = options;
	await waitForLoading(page, stepTimeoutMs);
	const cards = page.locator(ACCOUNT_CARDS);
	await cards.first().waitFor({ state: 'visible', timeout: stepTimeoutMs });

	// One entry per card ('' when a card has no label) so the index matches cards.nth(index).
	const accounts = await cards.evaluateAll(
		(nodes, selector) =>
			nodes.map((card) => (card.querySelector(selector)?.textContent ?? '').replace(/\s+/g, ' ').trim()),
		ACCOUNT_LABEL
	);
	const index = accountOptionIndex(accounts, request.accountSuffix);
	if (index === undefined) {
		throw new SyncError(
			'ACCOUNT_NOT_FOUND',
			`No single account ends with ${request.accountSuffix}`,
			accounts.filter(Boolean).join(' | ')
		);
	}

	// Clicking the account label on the summary card navigates directly to /account/account-detail.
	await cards.nth(index).locator(ACCOUNT_LABEL).first().click();

	await page.waitForURL(DETAIL_URL, { timeout: stepTimeoutMs });
	await waitForLoading(page, stepTimeoutMs);
	await page.locator(MONTH_SELECT).first().waitFor({ state: 'visible', timeout: stepTimeoutMs });
	log('movements: account detail open');
}

async function readVisibleRows(page: Page): Promise<MercantilRow[]> {
	return page.locator(MOVEMENT_ROWS).evaluateAll((rows) =>
		rows.map((row) => {
			const clean = (value: string | null | undefined): string => (value ?? '').replace(/\s+/g, ' ').trim();
			const iconAlt = row.querySelector('img.container-icon-currency')?.getAttribute('alt')?.trim().toLowerCase() ?? '';
			const indicator = iconAlt === 'deposit' ? 'CREDITO' : iconAlt === 'withdrawal' ? 'DEBITO' : '';
			const date = clean(row.querySelector('span.container-date-currency')?.textContent);
			const amountCell = row.querySelector('td.cdk-column-amountDetail');
			if (amountCell) {
				// Desktop 4-column layout (>= 1280px): Fecha | Referencia | Descripción | Monto (Bs.)
				const reference = clean(row.querySelector('td.cdk-column-referenceDetail')?.textContent);
				const description = clean(row.querySelector('td.cdk-column-descriptionDetail')?.textContent);
				const amount = clean(amountCell.textContent);
				return { date, reference, description, indicator, amount };
			}
			// Responsive 2-column layout (< 1280px): Descripción (stacked) | Monto(Bs.)
			const dateCol = row.querySelector('td.cdk-column-dateDetail');
			const reference = clean(dateCol?.querySelector('span.operation-value.text-blue')?.textContent);
			const description =
				[...(dateCol?.querySelectorAll('span.operation-value:not(.text-blue)') ?? [])]
					.map((el) => clean(el.textContent))
					.filter(Boolean)
					.pop() ?? '';
			const amount = clean(row.querySelector('td.cdk-column-referenceDetail span.operation-value')?.textContent);
			return { date, reference, description, indicator, amount };
		})
	);
}

async function waitForRowsHydrated(page: Page, expectedMonthSuffix: string, minRows: number, timeoutMs: number): Promise<boolean> {
	await waitForLoading(page, timeoutMs);
	return page
		.waitForFunction(
			({ rowSelector, suffix, minimum, emptyPattern }) => {
				const rows = [...document.querySelectorAll(rowSelector)];
				if (rows.length === 0) {
					return new RegExp(emptyPattern, 'i').test(document.body.innerText);
				}
				if (rows.length < minimum) {
					return false;
				}
				const firstDate = (rows[0]?.querySelector('span.container-date-currency')?.textContent ?? '').trim();
				if (!firstDate.endsWith(suffix)) {
					return false;
				}
				return rows.every((row) => {
					const date = (row.querySelector('span.container-date-currency')?.textContent ?? '').trim();
					const alt = row.querySelector('img.container-icon-currency')?.getAttribute('alt')?.trim().toLowerCase() ?? '';
					const desktopAmount = row.querySelector('td.cdk-column-amountDetail');
					const amount = (
						(desktopAmount ?? row.querySelector('td.cdk-column-referenceDetail span.operation-value'))?.textContent ?? ''
					).trim();
					const desc = desktopAmount
						? (row.querySelector('td.cdk-column-descriptionDetail')?.textContent ?? '').trim()
						: [...row.querySelectorAll('td.cdk-column-dateDetail span.operation-value:not(.text-blue)')]
								.map((el) => (el.textContent ?? '').trim())
								.filter(Boolean)
								.pop();
					return (
						/^\d{2}\/\d{2}\/\d{4}$/.test(date) &&
						(alt === 'deposit' || alt === 'withdrawal') &&
						amount !== '' &&
						Boolean(desc)
					);
				});
			},
			{
				rowSelector: MOVEMENT_ROWS,
				suffix: expectedMonthSuffix,
				minimum: minRows,
				emptyPattern: NO_MOVEMENTS_EMPTY.source
			},
			{ timeout: timeoutMs }
		)
		.then(() => true)
		.catch(() => false);
}

/** After a full batch, how many more times to scroll and wait before taking a silent list as complete. */
export const MAX_EMPTY_WAITS = 2;

/**
 * Decision after waiting for the next batch following a FULL batch.
 * `timeouts` counts the consecutive waits that ended with no response and no
 * new row, this one included. A timeout is not an error: the site may send
 * nothing once the list is exhausted (e.g. an exact multiple of the batch
 * size), so the list is taken as complete after the retries.
 */
export function nextBatchStep(
	outcome: { responded: boolean; rowsGrew: boolean },
	timeouts: number
): 'continue' | 'retry' | 'complete' {
	if (outcome.responded || outcome.rowsGrew) {
		return 'continue';
	}
	return timeouts <= MAX_EMPTY_WAITS ? 'retry' : 'complete';
}

async function collectCurrentMonth(
	page: Page,
	monthOption: ResolvedMonthOption,
	request: ExportRequest,
	options: MercantilGatewayOptions
): Promise<{ rows: MercantilRow[]; hitLastReference: boolean }> {
	const { stepTimeoutMs } = options;
	const expectedSuffix = `/${String(monthOption.month).padStart(2, '0')}/${monthOption.year}`;
	const hydrated = await waitForRowsHydrated(page, expectedSuffix, 1, stepTimeoutMs);
	if (!hydrated) {
		throw new SyncError(
			'BANK_UNAVAILABLE',
			'The movements table did not load for the requested month',
			`month=${expectedSuffix.slice(1)}`
		);
	}

	let previousCount = 0;
	let timeouts = 0;
	for (let batch = 0; ; batch++) {
		const rawRows = await readVisibleRows(page);
		const realRows = rawRows.filter((row) => !isSyntheticSummaryRow(row.reference, row.description));
		const hitLastReference =
			request.lastReference !== undefined &&
			request.lastReference !== '' &&
			realRows.some((row) => row.reference.trim() === request.lastReference);

		const lastReal = realRows[realRows.length - 1];
		const lastDate = lastReal ? parseMercantilDate(lastReal.date) : undefined;
		const passedFrom = lastDate !== undefined && lastDate < request.from;

		const finish = (): { rows: MercantilRow[]; hitLastReference: boolean } => {
			const filtered = realRows.filter((row) => {
				const bookedOn = parseMercantilDate(row.date);
				// Keep unparseable dates so MercantilOnlineParser fails cleanly with PARSE_FAILED.
				return bookedOn === undefined || (bookedOn >= request.from && bookedOn <= request.to);
			});
			return { rows: filtered, hitLastReference };
		};
		const delta = rawRows.length - previousCount;
		const fullBatchLoaded = delta >= BATCH_SIZE;
		// While retrying a silent wait there is no new batch yet: that is not a short batch.
		if ((!fullBatchLoaded && timeouts === 0) || hitLastReference || passedFrom) {
			return finish();
		}
		if (batch === MAX_SCROLL_BATCHES) {
			throw new SyncError(
				'EXPORT_FAILED',
				'The movements table kept loading full batches past the scroll limit',
				`month=${expectedSuffix.slice(1)} loadedRows=${rawRows.length}`
			);
		}

		previousCount = rawRows.length;
		const waitTimeout = Math.min(stepTimeoutMs, 6_000);
		const nextBatchResponse = page
			.waitForResponse(
				(response) => response.url().includes('/accounts/movements') && response.request().method() === 'POST',
				{ timeout: waitTimeout }
			)
			.then(() => true)
			.catch(() => false);

		const lastRowLocator = page.locator(MOVEMENT_ROWS).last();
		await lastRowLocator.scrollIntoViewIfNeeded().catch(() => undefined);
		await page.mouse.wheel(0, 2_500).catch(() => undefined);
		await page
			.evaluate(() => {
				const maxScroll = Math.max(document.documentElement.scrollHeight, document.body.scrollHeight);
				if (maxScroll > 0) {
					window.scrollTo(0, maxScroll);
				}
				window.dispatchEvent(new Event('scroll'));
			})
			.catch(() => undefined);

		const responded = await nextBatchResponse;
		const rowsGrew = await waitForRowsHydrated(page, expectedSuffix, previousCount + 1, 4_000);
		const step = nextBatchStep({ responded, rowsGrew }, responded || rowsGrew ? 0 : timeouts + 1);
		if (step === 'complete') {
			// Never account data here: only the month and a count.
			options.log(
				`movements: warning: ${expectedSuffix.slice(1)} ended after ${MAX_EMPTY_WAITS + 1} silent waits following a full batch (${rawRows.length} rows)`
			);
			return finish();
		}
		timeouts = step === 'retry' ? timeouts + 1 : 0;
	}
}

function currentCaracasYear(): number {
	const year = new Intl.DateTimeFormat('en-CA', { timeZone: 'America/Caracas', year: 'numeric' }).format(new Date());
	return Number(year);
}

async function collectMovements(page: Page, request: ExportRequest, options: MercantilGatewayOptions): Promise<MercantilRow[]> {
	const { log, stepTimeoutMs } = options;
	const monthSelect = page.locator(MONTH_SELECT).first();
	const hintText = await page.locator(MONTH_HINT).first().innerText().catch(() => '');
	const hintYearMatch = /\b((?:19|20)\d{2})\b/.exec(hintText);
	const anchorYear = hintYearMatch ? Number(hintYearMatch[1]) : currentCaracasYear();

	await monthSelect.click();
	const optionLocator = page.locator(MONTH_OPTIONS);
	await optionLocator.first().waitFor({ state: 'visible', timeout: stepTimeoutMs });
	const { optionTexts, initialSelectedIndex } = await optionLocator.evaluateAll((nodes) => ({
		optionTexts: nodes.map((node) => (node.textContent ?? '').replace(/\s+/g, ' ').trim()),
		initialSelectedIndex: nodes.findIndex((node) => node.getAttribute('aria-selected') === 'true')
	}));
	await page.keyboard.press('Escape');
	await page.locator('div[role="listbox"]').waitFor({ state: 'hidden', timeout: stepTimeoutMs }).catch(() => undefined);

	const targetMonths = resolveMonthOptions(optionTexts, anchorYear).filter(
		(option) => option.start <= request.to && option.end >= request.from
	);
	if (targetMonths.length === 0) {
		log('movements: requested range outside available 12-month window');
		return [];
	}

	let activeIndex = initialSelectedIndex;
	const collected: MercantilRow[] = [];
	for (const monthOption of targetMonths) {
		if (monthOption.index !== activeIndex) {
			await monthSelect.click();
			const opt = page.locator(MONTH_OPTIONS).nth(monthOption.index);
			await opt.waitFor({ state: 'visible', timeout: stepTimeoutMs });
			await opt.scrollIntoViewIfNeeded().catch(() => undefined);
			await Promise.all([
				page
					.waitForResponse(
						(response) => response.url().includes('/accounts/movements') && response.request().method() === 'POST',
						{ timeout: stepTimeoutMs }
					)
					.catch(() => undefined),
				opt.click()
			]);
			activeIndex = monthOption.index;
		}

		const { rows, hitLastReference } = await collectCurrentMonth(page, monthOption, request, options);
		collected.push(...rows);
		log(`movements: ${monthOption.year}-${String(monthOption.month).padStart(2, '0')} yielded ${rows.length} rows`);
		if (hitLastReference) {
			log('movements: stopped at lastReference');
			break;
		}
	}

	return collected;
}

async function logout(page: Page, log: Log): Promise<void> {
	await waitForLoading(page, 5_000);
	await page.keyboard.press('Escape').catch(() => undefined);
	const logoutItem = page.locator(LOGOUT_ITEM).first();
	if (!(await isVisible(logoutItem)) && (await isVisible(page.locator(MENU_TOGGLE)))) {
		await page.locator(MENU_TOGGLE).first().click().catch(() => undefined);
	}
	await logoutItem.click({ timeout: 5_000 });
	await page.waitForURL(LOGIN_PATH_URL, { timeout: 10_000 });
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
	return new Intl.DateTimeFormat('en-CA', { timeZone: 'America/Caracas' }).format(new Date()).replaceAll('-', '');
}

export class MercantilGateway implements BankGateway {
	readonly bank = 'mercantil';
	readonly #options: MercantilGatewayOptions;

	constructor(options: MercantilGatewayOptions) {
		this.#options = options;
	}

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
					channel: 'chromium',
					headless,
					locale: 'es-VE',
					timezoneId: 'America/Caracas',
					viewport: { width: 1280, height: 800 },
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
			await openAccountDetail(page, request, this.#options);
			const rows = await collectMovements(page, request, this.#options);
			return {
				format: MERCANTIL_FORMAT,
				fileName: `mercantil-movimientos-${request.accountSuffix}-${today()}.tsv`,
				text: toTsv(rows)
			};
		} catch (error) {
			if (error instanceof errors.TimeoutError && !signal.aborted) {
				throw new SyncError('BANK_UNAVAILABLE', 'The bank site did not respond as expected', safePageUrl(page?.url()));
			}
			if (!signal.aborted && !(error instanceof SyncError) && page?.isClosed()) {
				throw new SyncError(
					'BANK_UNAVAILABLE',
					'The bank site closed the browser window',
					signedIn ? 'after login' : 'during login'
				);
			}
			throw error;
		} finally {
			signal.removeEventListener('abort', stop);
			if (signedIn && page && !signal.aborted) {
				await logout(page, log).catch(() => log('logout: failed'));
			}
			await context.close().catch(() => undefined);
			await profiles.scrub(profileDir).catch(() => undefined);
		}
	}
}
