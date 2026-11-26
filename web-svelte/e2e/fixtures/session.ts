import type { Page, Route } from '@playwright/test';
import * as data from './data';

/** Mirrors TOKEN_KEY / EXPIRES_KEY of session-sync.ts. */
const TOKEN_KEY = 'facturador.token';
const EXPIRES_KEY = 'facturador.token_expires_at';
const API = '**/api/v1/**';

const json = (route: Route, body: unknown, status = 200) =>
	route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) });

/** Resolves a GET against the fixtures; `null` means "no such endpoint". */
function resolve(path: string, params: URLSearchParams): unknown {
	const own = path.replace(/^\/api\/v1/, '');
	const table: Record<string, unknown> = {
		'/me': data.USER,
		'/accounts': data.ACCOUNTS,
		'/me/grants': data.GRANTS,
		'/users': data.USERS,
		'/admin/backups': data.BACKUPS,
		'/admin/backups/settings': data.BACKUP_SETTINGS,
		'/exchange-rates/suggestion': { available: false, reason: 'source_unavailable' }
	};
	if (own in table) return table[own];
	const match = own.match(/^\/accounts\/\d+\/([a-z-]+)(?:\/(\d+))?(?:\/([a-z-]+))?$/);
	if (!match) return null;
	const [, resource, id, sub] = match;
	switch (resource) {
		case 'settings':
			return data.SETTINGS;
		case 'mail-senders':
			return data.MAIL_SENDERS;
		case 'clients':
			return data.CLIENTS;
		case 'taxes':
			return data.TAXES;
		case 'withholdings':
			return data.WITHHOLDINGS;
		case 'exports':
			return data.EXPORTS;
		case 'recurring-invoices':
			return id && sub === 'runs' ? data.RECURRING_RUNS : data.RECURRING;
		case 'bank-accounts':
			return id && sub === 'statements' ? data.STATEMENTS : data.BANK_ACCOUNTS;
		case 'bank-movements': {
			const offset = Number(params.get('offset') ?? 0);
			const limit = Number(params.get('limit') ?? data.MOVEMENTS.length);
			return data.MOVEMENTS.slice(offset, offset + limit);
		}
		case 'invoices': {
			if (id && sub === 'bank-links') return { currency_code: 'VES', links: [], applied: 0, applied_cents: 0 };
			if (id && sub === 'attachments') return Number(id) === 1 ? [data.ATTACHMENT] : [];
			if (id) return data.INVOICES.find((invoice) => invoice.id === Number(id)) ?? null;
			if (sub === 'next-number') return { invoice_number: 'F-000009' };
			const direction = params.get('direction') ?? 'issued';
			return data.INVOICES.filter((invoice) => invoice.direction === direction);
		}
		default:
			return null;
	}
}

/** Serves every API call from the fixtures and installs a valid stored session. */
export async function mockApi(page: Page): Promise<void> {
	await page.addInitScript(
		([tokenKey, expiresKey]) => {
			localStorage.setItem(tokenKey, 'e2e-token');
			localStorage.setItem(expiresKey, '2099-01-01T00:00:00Z');
		},
		[TOKEN_KEY, EXPIRES_KEY]
	);
	await page.route(API, (route) => {
		const request = route.request();
		const url = new URL(request.url());
		if (request.method() === 'GET') {
			const body = resolve(url.pathname, url.searchParams);
			return body === null ? json(route, { error: { code: 'not_found', message: 'not found' } }, 404) : json(route, body);
		}
		if (request.method() === 'PUT' && url.pathname.endsWith('/send-by-email')) {
			return json(route, { ...data.ATTACHMENT, send_by_email: request.postDataJSON().send_by_email });
		}
		if (request.method() === 'POST' && url.pathname.endsWith('/mail-senders')) return json(route, data.NEW_MS_SENDER, 201);
		if (request.method() === 'POST' && url.pathname.endsWith('/microsoft/connect')) return json(route, data.MS_CONNECT);
		if (request.method() === 'POST' && url.pathname.endsWith('/microsoft/poll')) return json(route, { status: 'pending', sender: null, message: null });
		if (url.pathname.endsWith('/auth/refresh')) return json(route, { token: 'e2e-token', expires_at: '2099-01-01T00:00:00Z', user: data.USER });
		return json(route, {});
	});
}

/** Same fixtures but without a stored session, for the login page. */
export async function mockSignedOut(page: Page): Promise<void> {
	await page.route(API, (route) => json(route, { error: { code: 'unauthorized', message: 'no' } }, 401));
}
