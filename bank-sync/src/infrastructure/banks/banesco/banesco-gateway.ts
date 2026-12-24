// BanescOnline adapter. The site is ASP.NET WebForms with no JSON API, so a
// real Chromium drives it and the bank's own device-fingerprint scripts run as
// they do for a person.
//
// Login, all inside the iframe #ctl00_cp_frmAplicacion:
//   1. LoginDNA.aspx       #txtUsuario
//   2. AU_ValDNA.aspx      #txtPrimeraR, #txtSegundaR (only for an unrecognized
//                          device; two random questions from the user's set)
//   3. ContrasenaDNA.aspx  #txtClave, plus the frequent-use box CBMachine when
//                          the device is unrecognized
//   -> Default.aspx, or Comunes/Error.aspx with the reason as plain text
//      (seen 2026-12-24: expired password)
// Export: MovimientosCuenta.aspx (range query) -> Exportar.aspx (predefined
// format) -> .txt download, the format the backend's BanescoTxtParser reads.

import { chromium, errors, type FrameLocator, type Page } from 'playwright';

import { launchWithin } from '../../../application/abortable.ts';
import { safePageUrl } from '../../../application/page-url.ts';
import type { BankGateway } from '../../../application/ports.ts';
import { SyncError } from '../../../domain/errors.ts';
import type { ExportRequest } from '../../../domain/export-request.ts';
import { findAnswer } from '../../../domain/security-questions.ts';
import type { StatementFile } from '../../../domain/statement.ts';
import type { BrowserProfiles } from '../../browser/browser-profiles.ts';
import { BANESCO_FORMAT } from './banesco-parser.ts';
import { decodeStatementBytes, isLoginErrorPage, loginErrorPageFailure, pickAccountOption, toBanescoDate } from './banesco-format.ts';

const BASE = 'https://www.banesconline.com';
const LOGIN_URL = `${BASE}/mantis/Website/Login.aspx`;
const MOVEMENTS_URL = `${BASE}/Mantis/WebSite/ConsultaMovimientosCuenta/MovimientosCuenta.aspx`;
const LOGOUT_URL = `${BASE}/Mantis/WebSite/salir.aspx`;
const LOGIN_FRAME = '#ctl00_cp_frmAplicacion';
const QUESTION_FIELDS = ['txtPrimeraR', 'txtSegundaR'];
const FREQUENT_USE_BOX = 'CBMachine';
const MAX_LOGIN_STEPS = 6;
const HOME_URL = /\/Default\.aspx/i;


export interface BanescoGatewayOptions {
	profiles: BrowserProfiles;
	headless: boolean;
	stepTimeoutMs: number;
	/** Progress messages; never receives credentials or statement contents. */
	log: (message: string) => void;
}

type Log = BanescoGatewayOptions['log'];

/** Text of a SweetAlert box, which is how the bank reports errors. */
async function visibleAlert(page: Page): Promise<string | undefined> {
	for (const frame of page.frames()) {
		const box = frame.locator('.swal2-html-container:visible, .swal2-title:visible').first();
		if ((await box.count()) > 0) {
			return (await box.innerText()).trim();
		}
	}
	return undefined;
}

/** Text of the bank's login error page when a frame shows it. */
async function loginErrorPageText(page: Page): Promise<string | undefined> {
	const frame = page.frames().find((candidate) => isLoginErrorPage(candidate.url()));
	return frame?.locator('body').innerText().catch(() => '');
}

/** Structure of the login frame's form (names, ids, types; never values) to diagnose an unmapped page. */
async function describeForm(frame: FrameLocator): Promise<string> {
	return frame
		.locator('body')
		.evaluate((body) => {
			const doc = body.ownerDocument;
			const form = doc.forms[0];
			const fields = form
				? [...form.elements]
						.map((element) => element as HTMLInputElement)
						.filter((element) => element.name && element.type !== 'hidden')
						.map((element) => `${element.name}[${element.type}]#${element.id}`)
				: [];
			return `url=${doc.location.pathname} fields=${fields.join(',')}`;
		})
		.catch(() => 'form unavailable');
}

async function isVisible(frame: FrameLocator, selector: string): Promise<boolean> {
	return frame.locator(selector).first().isVisible().catch(() => false);
}

/** Text before each answer field, in document order: it holds that field's question. */
async function questionTexts(frame: FrameLocator): Promise<string[]> {
	return frame.locator('body').evaluate((body, ids) => {
		const doc = body.ownerDocument;
		const walker = doc.createTreeWalker(body, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
		const texts: string[] = [];
		let current = '';
		for (let node = walker.nextNode(); node; node = walker.nextNode()) {
			if (node.nodeType === Node.TEXT_NODE) {
				const parent = node.parentElement?.tagName;
				if (parent !== 'SCRIPT' && parent !== 'STYLE') {
					current += ` ${node.textContent ?? ''}`;
				}
			} else if (ids.includes((node as Element).id)) {
				texts.push(current.replace(/\s+/g, ' ').trim());
				current = '';
			}
		}
		return texts;
	}, QUESTION_FIELDS);
}

async function answerSecurityQuestions(frame: FrameLocator, request: ExportRequest): Promise<void> {
	const texts = await questionTexts(frame);
	const answers = QUESTION_FIELDS.map((_, index) =>
		findAnswer(texts[index] ?? '', request.credentials.securityAnswers)
	);
	// Only the question's own words: the tail of the text before each field.
	const missing = QUESTION_FIELDS.flatMap((_, index) =>
		answers[index] ? [] : [(texts[index] ?? '').slice(-160)]
	);
	if (missing.length > 0) {
		throw new SyncError(
			'SECURITY_QUESTION_UNKNOWN',
			'The bank asked security questions with no stored answer',
			missing.join(' || ')
		);
	}
	for (const [index, id] of QUESTION_FIELDS.entries()) {
		await frame.locator(`#${id}`).fill(answers[index] as string);
	}
	await frame.locator('#bAceptar').first().click();
}

/** Ticks "frequent use" so the bank remembers the browser profile and skips the questions next time. */
async function markFrequentUse(frame: FrameLocator, log: Log): Promise<void> {
	const result = await frame.locator('body').evaluate((body, name) => {
		const doc = body.ownerDocument;
		const boxes = [...doc.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')];
		const box =
			boxes.find((candidate) => candidate.name === name || candidate.id === name) ??
			boxes.find((candidate) => {
				const label = candidate.id ? doc.querySelector(`label[for="${candidate.id}"]`) : null;
				const text = `${label?.textContent ?? ''} ${candidate.closest('label, td, div, span')?.textContent ?? ''}`;
				return /frecuente/i.test(text);
			});
		if (!box) {
			return 'not offered';
		}
		if (!box.checked) {
			box.click();
		}
		return `checked ${box.name || box.id}`;
	}, FREQUENT_USE_BOX);
	log(`login: frequent-use ${result}`);
}

/** Each step is detected by what is on screen instead of assuming a fixed order. Exported to drive it against a fake bank. */
export async function login(page: Page, request: ExportRequest, options: BanescoGatewayOptions): Promise<void> {
	const { log, stepTimeoutMs } = options;
	let dialogMessage: string | undefined;
	let passwordSubmitted = false;
	page.on('dialog', (dialog) => {
		dialogMessage = dialog.message();
		// Rejects if the page closes meanwhile; that must not become an unhandled rejection.
		dialog.dismiss().catch(() => undefined);
	});

	await page.goto(LOGIN_URL);
	const frame = page.frameLocator(LOGIN_FRAME);

	for (let step = 0; step < MAX_LOGIN_STEPS; step++) {
		await page.waitForLoadState('load');
		if (HOME_URL.test(page.url())) {
			log('login: signed in');
			return;
		}
		const alert = dialogMessage ?? (await visibleAlert(page));
		if (alert) {
			throw new SyncError('LOGIN_REJECTED', 'The bank rejected the login', alert);
		}
		const errorPageText = await loginErrorPageText(page);
		if (errorPageText !== undefined) {
			throw loginErrorPageFailure(errorPageText, passwordSubmitted);
		}

		if (await isVisible(frame, '#txtUsuario')) {
			log('login: username step');
			await frame.locator('#txtUsuario').fill(request.credentials.username);
			await frame.locator('#bAceptar').first().click();
		} else if (await isVisible(frame, `#${QUESTION_FIELDS[0]}`)) {
			log('login: security questions step');
			await answerSecurityQuestions(frame, request);
		} else if (await isVisible(frame, '#txtClave')) {
			log('login: password step');
			await frame.locator('#txtClave').fill(request.credentials.password);
			await markFrequentUse(frame, log);
			passwordSubmitted = true;
			await frame.locator('#bAceptar').first().click();
		} else {
			await page.waitForTimeout(1_000);
			continue;
		}

		await page.waitForURL(HOME_URL, { timeout: stepTimeoutMs }).catch(() => undefined);
	}

	throw new SyncError(
		'BANK_UNAVAILABLE',
		'Login did not reach the home page',
		await describeForm(frame)
	);
}

async function download(page: Page, request: ExportRequest, options: BanescoGatewayOptions): Promise<StatementFile> {
	const { log, stepTimeoutMs } = options;
	await page.goto(MOVEMENTS_URL);

	const accountSelect = page.locator('#ctl00_cp_ddlCuenta');
	const accountOptions = await accountSelect
		.locator('option')
		.evaluateAll((nodes) =>
			nodes.map((node) => ({ value: (node as HTMLOptionElement).value, text: node.textContent ?? '' }))
		);
	const value = pickAccountOption(accountOptions, request.accountSuffix);
	if (!value) {
		throw new SyncError(
			'ACCOUNT_NOT_FOUND',
			`No single account ends with ${request.accountSuffix}`,
			accountOptions.map((option) => option.text.trim()).filter(Boolean).join(' | ')
		);
	}
	// Choosing the account posts the page back.
	await Promise.all([page.waitForLoadState('load'), accountSelect.selectOption(value)]);
	await page.waitForLoadState('networkidle');
	log('export: account selected');

	// The date fields stay disabled until the "range" option is chosen.
	await page.locator('#ctl00_cp_rdbRango').check();
	await page.locator('#ctl00_cp_dtFechaDesde').fill(toBanescoDate(request.from));
	await page.locator('#ctl00_cp_dtFechaHasta').fill(toBanescoDate(request.to));
	await Promise.all([page.waitForLoadState('load'), page.locator('#ctl00_cp_btnMostrar').click()]);
	await page.waitForLoadState('networkidle');

	const alert = await visibleAlert(page);
	if (alert) {
		throw new SyncError('EXPORT_FAILED', 'The bank rejected the query', alert);
	}

	await Promise.all([
		page.waitForURL(/Exportar\.aspx/i),
		page.locator('input[type="submit"][value="Exportar"]').click()
	]);
	log('export: format page');

	await page.locator('#ctl00_cp_optPredeterminada').check();
	const [file] = await Promise.all([
		page.waitForEvent('download', { timeout: stepTimeoutMs }),
		page.locator('#ctl00_cp_btnOk').click()
	]);
	const chunks: Buffer[] = [];
	for await (const chunk of await file.createReadStream()) {
		chunks.push(chunk as Buffer);
	}
	log('export: file downloaded');
	return {
		format: BANESCO_FORMAT,
		fileName: file.suggestedFilename(),
		text: decodeStatementBytes(Buffer.concat(chunks))
	};
}

export class BanescoGateway implements BankGateway {
	readonly bank = 'banesco';
	readonly #options: BanescoGatewayOptions;

	constructor(options: BanescoGatewayOptions) {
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
					// Full Chromium in new headless mode, not the stripped headless
					// shell, so the device fingerprint matches a regular browser.
					channel: 'chromium',
					headless,
					acceptDownloads: true,
					locale: 'es-VE',
					timezoneId: 'America/Caracas'
				}),
			signal,
			async (late) => {
				// Launched after the deadline: close it and drop the session state it wrote.
				await late.close().catch(() => undefined);
				await profiles.scrub(profileDir).catch(() => undefined);
			}
		);
		// Closing the context makes every pending browser call fail, which
		// unwinds the flow below; the use case turns that into TIMEOUT.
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
			signal.throwIfAborted();
			page = context.pages()[0] ?? (await context.newPage());
			page.setDefaultTimeout(stepTimeoutMs);
			await login(page, request, this.#options);
			signedIn = true;
			return await download(page, request, this.#options);
		} catch (error) {
			if (error instanceof errors.TimeoutError && !signal.aborted) {
				throw new SyncError('BANK_UNAVAILABLE', 'The bank site did not respond as expected', safePageUrl(page?.url()));
			}
			throw error;
		} finally {
			signal.removeEventListener('abort', stop);
			// The bank allows one session per user; leave it closed when the browser still can.
			if (signedIn && page && !signal.aborted) {
				await page.goto(LOGOUT_URL).catch(() => undefined);
				log('logout: done');
			}
			await context.close().catch(() => undefined);
			await profiles.scrub(profileDir).catch(() => undefined);
		}
	}
}
