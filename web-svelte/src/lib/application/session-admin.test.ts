import { describe, expect, it, vi } from 'vitest';
import type { AccountAccess, User } from '#lib/domain';
import type { AccountPort, AuthPort, ConnectionPort, SettingsPort } from './ports';
import { AuthService, Session } from './session';

const base: User = { id: 1, username: 'ana', displayName: 'Ana', role: 'user', adminGranted: false, canAdmin: false, disabled: false, mustChangePassword: false, createdAt: '', email: null, emailVerified: false, mfaEnabled: false, hasPasskeys: false };
const pure: User = { ...base, role: 'admin', canAdmin: true };
const owner: AccountAccess = { owner: { id: 1, username: 'ana', displayName: 'Ana' }, permission: 'owner' };
const shared = (id: number, permission: AccountAccess['permission']): AccountAccess => ({ owner: { id, username: `u${id}`, displayName: `U${id}` }, permission });

function build(user: User) {
	const connection: ConnectionPort = { setToken: () => {}, setLocale: vi.fn() };
	const auth = { me: vi.fn(async () => user), login: async () => ({ token: 't', expiresAt: '2099-01-01T00:00:00Z', user }), changePassword: vi.fn(async () => ({ ...user, mustChangePassword: false })) } as unknown as AuthPort;
	const accounts = { accounts: vi.fn(async () => [owner, shared(2, 'full')]) } as unknown as AccountPort;
	const settings = { getSettings: vi.fn(async () => ({ locale: 'en' })) } as unknown as SettingsPort;
	return { service: new AuthService(connection, auth, accounts, settings), accounts, settings, auth };
}

describe('Session permissions', () => {
	it('treats full like the owner for writing and lists it among the shared accounts', () => {
		const session = new Session(base, '', [owner, shared(2, 'full'), shared(3, 'read')]);
		expect(session.canWrite).toBe(true);
		session.select(2);
		expect(session.canWrite).toBe(true);
		expect(session.isOwnActive).toBe(false);
		session.select(3);
		expect(session.canWrite).toBe(false);
		expect(session.sharedWithMe().map((a) => a.permission)).toEqual(['full', 'read']);
	});

	it('gives a pure administrator no business accounts', () => {
		const session = new Session(pure, '', [owner]);
		expect(session.pureAdmin).toBe(true);
		expect(session.accounts).toEqual([]);
		expect(session.canAdmin).toBe(true);
	});

	it('reads canAdmin from the user, not from the role', () => {
		expect(new Session({ ...base, adminGranted: true, canAdmin: true }, '', []).canAdmin).toBe(true);
		expect(new Session(base, '', []).canAdmin).toBe(false);
	});
});

describe('AuthService.resume', () => {
	it('skips the business calls for a pure administrator (they would answer 403)', async () => {
		const { service, accounts, settings } = build(pure);
		const { session, settings: loaded } = await service.resume('t', '2099-01-01T00:00:00Z', 'es');
		expect(accounts.accounts).not.toHaveBeenCalled();
		expect(settings.getSettings).not.toHaveBeenCalled();
		expect(session.accounts).toEqual([]);
		expect(loaded.locale).toBe('es');
	});

	it('defers every account call while the password change is pending, then loads them', async () => {
		const pending = { ...base, mustChangePassword: true };
		const { service, accounts, settings } = build(pending);
		const { session } = await service.resume('t', '2099-01-01T00:00:00Z', 'es');
		expect(accounts.accounts).not.toHaveBeenCalled();
		expect(settings.getSettings).not.toHaveBeenCalled();
		const changed = await service.changePassword('old', 'new-password');
		expect(changed.mustChangePassword).toBe(false);
		const loaded = await service.completeStart(session, changed, 'es');
		expect(accounts.accounts).toHaveBeenCalledOnce();
		expect(loaded.locale).toBe('en');
		expect(session.user.mustChangePassword).toBe(false);
		expect(session.accounts.map((a) => a.owner.id)).toEqual([1, 2]);
	});

	it('loads accounts and settings as before for a normal user', async () => {
		const { service, accounts, settings } = build(base);
		await service.resume('t', '2099-01-01T00:00:00Z', 'es');
		expect(accounts.accounts).toHaveBeenCalledOnce();
		expect(settings.getSettings).toHaveBeenCalledOnce();
	});
});
