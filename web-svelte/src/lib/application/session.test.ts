import { describe, expect, it, vi } from 'vitest';
import { AppError } from './errors';
import type { AccountPort, AuthPort, ConnectionPort, SettingsPort } from './ports';
import { AuthService } from './session';

const user = { id: 1, username: 'ana', role: 'user' } as never;

function build(overrides: Partial<AuthPort> = {}, ports: { accounts?: AccountPort; settings?: SettingsPort } = {}) {
	const tokens: (string | null)[] = [];
	const log: string[] = [];
	const connection: ConnectionPort = {
		setToken: (t) => void tokens.push(t),
		setLocale: () => {}
	};
	const auth: AuthPort = {
		login: async () => ({ token: 'jwt', expiresAt: '2099-01-01T00:00:00Z', user }),
		me: async () => user,
		refresh: async () => ({ token: 'new', expiresAt: '2099-02-01T00:00:00Z' }),
		logout: async () => void log.push('logout'),
		loginMfa: async () => ({ token: 'jwt', expiresAt: '2099-01-01T00:00:00Z', user, mfaReset: false }),
		sendMfaEmail: async () => ({ emailHint: 'a***@x.co', expiresAt: '' }),
		changePassword: async () => user,
		recoverMfa: async () => ({ token: 'jwt', expiresAt: '2099-01-01T00:00:00Z', user, mfaReset: true }),
		...overrides
	};
	const accounts = ports.accounts ?? ({ accounts: async () => [] } as unknown as AccountPort);
	const settings = ports.settings ?? ({ getSettings: async () => ({ locale: 'es' }) } as unknown as SettingsPort);
	return { service: new AuthService(connection, auth, accounts, settings), tokens, log };
}

describe('AuthService', () => {
	it('resume asks for the account list and the settings at the same time, once the user is known', async () => {
		const log: string[] = [];
		let releaseAccounts!: () => void;
		const accounts = {
			accounts: () => {
				log.push('accounts');
				return new Promise((done) => (releaseAccounts = () => done([])));
			}
		} as unknown as AccountPort;
		const settings = {
			getSettings: async (id: number) => {
				log.push(`settings:${id}`);
				return { locale: 'es' };
			}
		} as unknown as SettingsPort;
		const { service } = build({ me: async () => (log.push('me'), user) }, { accounts, settings });
		const pending = service.resume('jwt', '2099-01-01T00:00:00Z', 'es');
		await new Promise((done) => setTimeout(done, 0));
		// The account list is still pending, and the settings were already requested.
		expect(log).toEqual(['me', 'accounts', 'settings:1']);
		releaseAccounts();
		expect((await pending).settings).toEqual({ locale: 'es' });
	});

	it('keeps the expiry after a resume', async () => {
		const { service } = build();
		const { session } = await service.resume('jwt', '2099-01-01T00:00:00Z', 'es');
		expect(session.expiresAt).toBe('2099-01-01T00:00:00Z');
	});

	it('returns the MFA challenge without installing any token', async () => {
		const { service, tokens } = build({
			login: async () => ({ mfaRequired: true, mfaToken: 'm', mfaExpiresAt: '' })
		});
		const outcome = await service.login('a', 'b', 'es');
		expect(outcome).toEqual({ mfaRequired: true, mfaToken: 'm', mfaExpiresAt: '' });
		expect(tokens.filter((t) => t !== null)).toEqual([]);
	});

	it('completes the MFA step like a normal login and keeps no refresh token', async () => {
		const { service, tokens } = build({
			loginMfa: async () => ({ token: 'jwt2', expiresAt: '2099-01-01T00:00:00Z', user, mfaReset: false })
		});
		const done = await service.loginMfa('m', '123456', 'es');
		expect(done.token).toBe('jwt2');
		expect(done.mfaReset).toBe(false);
		expect(tokens.at(-1)).toBe('jwt2');
		expect(JSON.stringify(done)).not.toContain('refresh');
	});

	it('recovery reports the reset', async () => {
		const { service, tokens } = build({
			recoverMfa: async () => ({ token: 'jwt3', expiresAt: '2099-01-01T00:00:00Z', user, mfaReset: true })
		});
		const done = await service.recoverMfa('m', '123456', 'es');
		expect(done.mfaReset).toBe(true);
		expect(tokens.at(-1)).toBe('jwt3');
	});

	it('forgets the token when the MFA step fails', async () => {
		const { service, tokens } = build({
			loginMfa: async () => {
				throw new AppError({ kind: 'unauthorized', message: 'x', code: 'mfa.token_invalid' });
			}
		});
		await expect(service.loginMfa('m', '1', 'es')).rejects.toBeInstanceOf(AppError);
		expect(tokens.at(-1)).toBeNull();
	});

	it('refresh answers the new token without installing it, adopt installs it', async () => {
		const { service, tokens } = build();
		const before = tokens.length;
		expect(await service.refresh()).toEqual({ token: 'new', expiresAt: '2099-02-01T00:00:00Z' });
		expect(tokens.length).toBe(before);
		service.adopt('new');
		expect(tokens.at(-1)).toBe('new');
	});

	it('logout calls the API then forgets the token', async () => {
		const { service, tokens, log } = build();
		await service.logout();
		expect(log).toEqual(['logout']);
		expect(tokens.at(-1)).toBeNull();
	});

	it('logout forgets the token after the bound when the revoke never answers', async () => {
		vi.useFakeTimers();
		try {
			const { service, tokens } = build({ logout: () => new Promise<void>(() => {}) });
			const done = service.logout();
			await vi.advanceTimersByTimeAsync(4_000);
			expect(tokens.at(-1)).not.toBeNull();
			await vi.advanceTimersByTimeAsync(1_500);
			await done;
			expect(tokens.at(-1)).toBeNull();
		} finally {
			vi.useRealTimers();
		}
	});

	it('logout ignores network errors', async () => {
		const { service, tokens } = build({
			logout: async () => {
				throw new AppError({ kind: 'transport', detail: 'down' });
			}
		});
		await service.logout();
		expect(tokens.at(-1)).toBeNull();
	});

	it('adopts a token renewed by another tab without calling the API', () => {
		const { service, tokens, log } = build();
		service.adopt('tab');
		expect(tokens.at(-1)).toBe('tab');
		expect(log).toEqual([]);
	});
});
