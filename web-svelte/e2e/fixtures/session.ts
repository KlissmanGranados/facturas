import type { Page, Route } from '@playwright/test';
import * as data from './data';
import { invoicePage, invoiceSummary, usageCounts, type FakeAnswer, type Note } from './invoice-pages';

/** Mirrors TOKEN_KEY / EXPIRES_KEY of session-sync.ts. */
const TOKEN_KEY = 'facturador.token';
const EXPIRES_KEY = 'facturador.token_expires_at';
const API = '**/api/v1/**';

const json = (route: Route, body: unknown, status = 200) =>
	route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) });

/** A 200 answer whose body is JSON `null` (`resolve` itself uses `null` for "no such endpoint"). */
const EMPTY = Symbol('empty');

/** An answer with its own status (a paged read refused with 400, for instance). */
class FakeResult {
	constructor(readonly answer: FakeAnswer) {}
}

/** Resolves a GET against the fixtures; `null` means "no such endpoint". */
function resolve(path: string, params: URLSearchParams, invoices: readonly Note[]): unknown {
	const usage = usageCounts(invoices);
	const own = path.replace(/^\/api\/v1/, '');
	const table: Record<string, unknown> = {
		'/me': data.USER,
		'/accounts': data.ACCOUNTS,
		'/me/grants': data.GRANTS,
		'/setup/status': { needs_setup: false },
		'/admin/mail/settings': data.SYSTEM_MAIL,
		'/users': data.USERS,
		'/tax-units': data.TAX_UNITS,
		'/admin/backups': data.BACKUPS,
		'/admin/backups/settings': data.BACKUP_SETTINGS,
		'/admin/bank-sync/settings': data.BANK_SYNC_SETTINGS,
		'/admin/bank-sync/cycles/active': EMPTY,
		'/admin/bank-sync/cycles/cycle-3': { cycle: data.BANK_SYNC_CYCLES[0], runs: data.BANK_SYNC_CYCLE_RUNS },
		'/admin/bank-sync/cycles': { items: data.BANK_SYNC_CYCLES, total: data.BANK_SYNC_CYCLES.length, limit: 10, offset: 0 },
		'/exchange-rates/suggestion': { available: false, reason: 'source_unavailable' }
	};
	if (own in table) return table[own];
	// Automation of a bank account: only the Banesco account (1) is offered it.
	const sync = own.match(/^\/accounts\/\d+\/bank-accounts\/(\d+)\/sync(?:\/([a-z]+))?$/);
	if (sync) {
		const [, bankAccount, part] = sync;
		if (part === 'providers') return Number(bankAccount) === 1 ? data.BANK_SYNC_OFFER : { providers: [], default_account_suffix: null };
		if (part === 'runs') return data.BANK_SYNC_RUNS;
		return Number(bankAccount) === 1 ? data.BANK_SYNC_CONFIG : EMPTY;
	}
	if (/^\/accounts\/\d+\/pockets\/1\/movements\/12\/attachments$/.test(own)) return [data.POCKET_ATTACHMENT];
	const match = own.match(/^\/accounts\/\d+\/([a-z-]+)(?:\/(\d+))?(?:\/([a-z-]+))?$/);
	if (!match) return null;
	const [, resource, id, sub] = match;
	switch (resource) {
		case 'settings':
			return data.SETTINGS;
		case 'mail-senders':
			return data.MAIL_SENDERS;
		case 'mail-templates':
			return sub === 'variables' ? data.TEMPLATE_VARIABLES : data.NO_TEMPLATES;
		// The server counts the invoices of each client, tax and withholding.
		case 'clients':
			return data.CLIENTS.map((client) => ({ ...client, invoice_count: usage.client(client.id) }));
		case 'taxes':
			return data.TAXES.map((tax) => ({ ...tax, invoice_count: usage.tax(tax.id) }));
		case 'withholdings':
			return data.WITHHOLDINGS.map((item) => ({ ...item, invoice_count: usage.withholding(item.id) }));
		case 'exports':
			return data.EXPORTS;
		case 'recurring-invoices':
			return id && sub === 'runs' ? data.RECURRING_RUNS : data.RECURRING;
		case 'bank-sync':
			return [data.BANK_SYNC_CONFIG_SUMMARY];
		case 'bank-accounts':
			return id && sub === 'statements' ? data.STATEMENTS : data.BANK_ACCOUNTS;
		case 'pockets':
			if (sub === 'movements') return Number(id) === 1 ? data.POCKET_MOVEMENTS : [];
			return id ? (data.POCKETS.find((pocket) => pocket.id === Number(id)) ?? null) : data.POCKETS;
		case 'bank-movements': {
			const offset = Number(params.get('offset') ?? 0);
			const limit = Number(params.get('limit') ?? data.MOVEMENTS.length);
			return data.MOVEMENTS.slice(offset, offset + limit);
		}
		case 'invoices': {
			if (id && sub === 'bank-links') return { currency_code: 'VES', links: [], applied: 0, applied_cents: 0 };
			if (id && sub === 'attachments') return Number(id) === 1 ? [data.ATTACHMENT] : [];
			if (id) return invoices.find((invoice) => invoice.id === Number(id)) ?? null;
			if (sub === 'next-number') {
				if (params.get('direction') === 'received') return { invoice_number: '000005' };
				return { invoice_number: params.get('fiscal') === 'false' ? 'NF-000002' : 'F-000009' };
			}
			// The bare-array list is not served: the web reads pages and the summary only, and a call to it fails the spec.
			if (sub === 'page') return new FakeResult(invoicePage(invoices, params, data.SETTINGS.currency_code));
			if (sub === 'summary') return new FakeResult(invoiceSummary(invoices, params));
			return null;
		}
		default:
			return null;
	}
}

/** Renders a template preview with the example values; unknown names answer 422 like the server. */
function previewResponse(body: { subject: string; body: string }): { status: number; body: unknown } {
	const examples = new Map(data.TEMPLATE_VARIABLES.variables.map((item) => [item.name, item.example]));
	let unknown: string | null = null;
	const render = (text: string) =>
		text.replace(/\{\{\s*([A-Za-z0-9_]+)\s*\}\}/g, (_all, name: string) => {
			if (!examples.has(name)) unknown ??= name;
			return examples.get(name) ?? '';
		});
	const rendered = { subject: render(body.subject), body: render(body.body) };
	if (unknown !== null) return { status: 422, body: { error: { code: 'mail_template.unknown_variable', message: `Variable desconocida: ${unknown}` } } };
	return { status: 200, body: rendered };
}

/** One request the fake server received. */
export interface Recorded {
	method: string;
	/** The path after `/api/v1`. */
	path: string;
	query: URLSearchParams;
}

/** Serves every API call from the fixtures; unless `signedIn` is false it also installs a valid stored session (otherwise the login page shows and `POST /auth/login` succeeds). `invoices` replaces the invoices it serves. */
export async function mockApi(page: Page, { signedIn = true, invoices = data.INVOICES }: { signedIn?: boolean; invoices?: readonly Note[] } = {}): Promise<Recorded[]> {
	const requests: Recorded[] = [];
	if (signedIn) {
		await page.addInitScript(
			([tokenKey, expiresKey]) => {
				localStorage.setItem(tokenKey, 'e2e-token');
				localStorage.setItem(expiresKey, '2099-01-01T00:00:00Z');
			},
			[TOKEN_KEY, EXPIRES_KEY]
		);
	}
	await page.route(API, (route) => {
		const request = route.request();
		const url = new URL(request.url());
		requests.push({ method: request.method(), path: url.pathname.replace(/^\/api\/v1/, ''), query: url.searchParams });
		if (request.method() === 'GET') {
			const body = resolve(url.pathname, url.searchParams, invoices);
			if (body instanceof FakeResult) return json(route, body.answer.body, body.answer.status);
			if (body === EMPTY) return json(route, null);
			return body === null ? json(route, { error: { code: 'not_found', message: 'not found' } }, 404) : json(route, body);
		}
		if (request.method() === 'PUT' && url.pathname.endsWith('/send-by-email')) {
			return json(route, { ...data.ATTACHMENT, send_by_email: request.postDataJSON().send_by_email });
		}
		if (request.method() === 'POST' && url.pathname.endsWith('/mail-templates/preview')) {
			const answer = previewResponse(request.postDataJSON());
			return json(route, answer.body, answer.status);
		}
		if (request.method() === 'POST' && url.pathname.endsWith('/mail-senders')) return json(route, data.NEW_MS_SENDER, 201);
		if (request.method() === 'POST' && url.pathname.endsWith('/microsoft/connect')) return json(route, data.MS_CONNECT);
		if (request.method() === 'POST' && url.pathname.endsWith('/microsoft/poll')) return json(route, { status: 'pending', sender: null, message: null });
		if (request.method() === 'POST' && url.pathname.endsWith('/auth/login')) return json(route, { token: 'e2e-token', expires_at: '2099-01-01T00:00:00Z', user: data.USER });
		if (url.pathname.endsWith('/auth/refresh')) return json(route, { token: 'e2e-token', expires_at: '2099-01-01T00:00:00Z', user: data.USER });
		return json(route, {});
	});
	return requests;
}

/** Same fixtures but without a stored session, for the login page. */
export async function mockSignedOut(page: Page): Promise<void> {
	await page.route(API, (route) => json(route, { error: { code: 'unauthorized', message: 'no' } }, 401));
}

/** Opens the automatic invoicing dialog of the first client: phone cards keep it inside the "Más acciones" menu. */
export async function openFirstClientRecurring(page: Page): Promise<void> {
	await page.getByRole('button', { name: 'Más acciones' }).first().click();
	await page.getByTestId('client-recurring').first().click();
}
