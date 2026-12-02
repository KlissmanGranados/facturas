import { describe, expect, it } from 'vitest';
import { AppError } from '#lib/application/errors';
import { emptySetup, type SystemMailDraft } from '#lib/domain';
import { HttpApi } from './api';

interface Call {
	url: string;
	method: string;
	body: unknown;
}

function fakeServer(status: number, body: unknown) {
	const calls: Call[] = [];
	const fetcher = (async (input: RequestInfo | URL, init?: RequestInit) => {
		calls.push({ url: String(input).replace('http://h/api/v1', ''), method: init?.method ?? 'GET', body: typeof init?.body === 'string' ? JSON.parse(init.body) : init?.body });
		return new Response(status === 204 ? null : JSON.stringify(body), { status });
	}) as typeof fetch;
	return { calls, api: new HttpApi('http://h', fetcher) };
}

const wireUser = { id: 7, username: 'luis', display_name: 'Luis', role: 'user', admin_granted: true, can_admin: true, disabled: true, must_change_password: true, created_at: '2026-01-01T00:00:00Z', email: null, email_verified: false, mfa_enabled: false, has_passkeys: false };

describe('user DTO', () => {
	it('maps the administration fields', async () => {
		const { api } = fakeServer(200, wireUser);
		expect(await api.me()).toMatchObject({ role: 'user', adminGranted: true, canAdmin: true, disabled: true, mustChangePassword: true });
	});

	it('defaults the new fields for an older server, deriving canAdmin from the role', async () => {
		const { api } = fakeServer(200, { id: 1, username: 'a', display_name: 'A', role: 'admin' });
		expect(await api.me()).toMatchObject({ role: 'admin', adminGranted: false, canAdmin: true, disabled: false, mustChangePassword: false });
	});
});

describe('first-run setup', () => {
	it('reads the status', async () => {
		const yes = fakeServer(200, { needs_setup: true });
		expect(await yes.api.setupNeeded()).toBe(true);
		expect(yes.calls[0]).toMatchObject({ url: '/setup/status', method: 'GET' });
		expect(await fakeServer(200, { needs_setup: false }).api.setupNeeded()).toBe(false);
	});

	it('creates the administrator with the token, trimmed', async () => {
		const { api, calls } = fakeServer(201, { ...wireUser, role: 'admin' });
		const user = await api.createFirstAdmin({ ...emptySetup(), token: ' tk ', username: ' root ', displayName: ' Root ', password: 'long-enough', confirm: 'long-enough' });
		expect(calls[0]).toEqual({ url: '/setup/admin', method: 'POST', body: { token: 'tk', username: 'root', display_name: 'Root', password: 'long-enough' } });
		expect(user.id).toBe(7);
	});

	it('surfaces the invalid token as a server error', async () => {
		const { api } = fakeServer(403, { error: { code: 'setup.token_invalid', message: 'Token inválido' } });
		const error = await api.createFirstAdmin(emptySetup()).catch((e) => e);
		expect(error).toBeInstanceOf(AppError);
		expect((error as AppError).hasCode('setup.token_invalid')).toBe(true);
	});
});

describe('user administration and password', () => {
	it('calls status, password and admin endpoints', async () => {
		const { api, calls } = fakeServer(200, wireUser);
		await api.setUserDisabled(7, true);
		await api.setUserPassword(7, 'new-password');
		await api.setUserAdmin(7, false);
		expect(calls).toEqual([
			{ url: '/users/7/status', method: 'PUT', body: { disabled: true } },
			{ url: '/users/7/password', method: 'PUT', body: { password: 'new-password' } },
			{ url: '/users/7/admin', method: 'PUT', body: { granted: false } }
		]);
	});

	it('changes the own password', async () => {
		const { api, calls } = fakeServer(200, { ...wireUser, must_change_password: false });
		const user = await api.changePassword('old', 'new-password');
		expect(calls[0]).toEqual({ url: '/me/password', method: 'PUT', body: { current_password: 'old', new_password: 'new-password' } });
		expect(user.mustChangePassword).toBe(false);
	});
});

describe('grants', () => {
	const grant = { reader: { id: 5, username: 'r', display_name: 'R' }, level: 'full', created_at: '2026-01-01T00:00:00Z' };

	it('uses /me/grants for the own account and the account route for a shared one', async () => {
		const { api, calls } = fakeServer(200, [grant]);
		const own = await api.grants(null);
		await api.grants(9);
		expect(calls.map((c) => c.url)).toEqual(['/me/grants', '/accounts/9/grants']);
		expect(own[0]).toMatchObject({ level: 'full', reader: { id: 5 } });
	});

	it('sends the level on add and change, and defaults an unknown level to read', async () => {
		const { api, calls } = fakeServer(200, { ...grant, level: undefined });
		const added = await api.grant(null, 'r', 'full');
		await api.grant(9, 'r', 'read');
		await api.setGrantLevel(null, 5, 'full');
		await api.setGrantLevel(9, 5, 'read');
		await api.revoke(9, 5);
		expect(calls).toEqual([
			{ url: '/me/grants', method: 'POST', body: { username: 'r', level: 'full' } },
			{ url: '/accounts/9/grants', method: 'POST', body: { username: 'r', level: 'read' } },
			{ url: '/me/grants/5', method: 'PUT', body: { level: 'full' } },
			{ url: '/accounts/9/grants/5', method: 'PUT', body: { level: 'read' } },
			{ url: '/accounts/9/grants/5', method: 'DELETE', body: undefined }
		]);
		expect(added.level).toBe('read');
	});

	it('reads the full permission of an account', async () => {
		const { api } = fakeServer(200, [{ owner: { id: 2, username: 'o', display_name: 'O' }, permission: 'full' }]);
		expect((await api.accounts())[0].permission).toBe('full');
	});
});

describe('system mail', () => {
	const draft: SystemMailDraft = { host: 'smtp.x.com', port: 465, tls: 'tls', username: 'u', fromEmail: 'a@x.com', fromName: 'S', enabled: true };
	const wire = { configured: true, host: 'smtp.x.com', port: 465, tls: 'tls', username: 'u', from_email: 'a@x.com', from_name: 'S', enabled: true, password_set: true, updated_at: '2026-02-01T10:00:00Z', updated_by: 3 };

	it('maps the settings, never exposing a password', async () => {
		const { api, calls } = fakeServer(200, wire);
		const mail = await api.getSystemMail();
		expect(calls[0]).toMatchObject({ url: '/admin/mail/settings', method: 'GET' });
		expect(mail).toMatchObject({ configured: true, host: 'smtp.x.com', port: 465, tls: 'tls', fromEmail: 'a@x.com', passwordSet: true, updatedAt: '2026-02-01T10:00:00Z', updatedBy: 3 });
		expect('password' in mail).toBe(false);
	});

	it('saves with keep/clear semantics', async () => {
		const { api, calls } = fakeServer(200, wire);
		await api.saveSystemMail(draft, { password: '', clear: false });
		await api.saveSystemMail(draft, { password: 'p', clear: false });
		await api.saveSystemMail(draft, { password: '', clear: true });
		const bodies = calls.map((c) => c.body as Record<string, unknown>);
		expect(calls[0]).toMatchObject({ url: '/admin/mail/settings', method: 'PUT' });
		expect('password' in bodies[0]).toBe(false);
		expect(bodies[0].clear_password).toBe(false);
		expect(bodies[1]).toMatchObject({ password: 'p', clear_password: false });
		expect(bodies[2].clear_password).toBe(true);
	});

	it('tests with the submitted settings only when given', async () => {
		const { api, calls } = fakeServer(204, null);
		await api.sendSystemMailTest(' to@x.com ');
		await api.sendSystemMailTest('to@x.com', { draft, secret: { password: 'p', clear: false } });
		expect(calls[0]).toEqual({ url: '/admin/mail/test', method: 'POST', body: { to: 'to@x.com' } });
		expect(calls[1].body).toMatchObject({ to: 'to@x.com', settings: { host: 'smtp.x.com', password: 'p', from_email: 'a@x.com' } });
	});
});
