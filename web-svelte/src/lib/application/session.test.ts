import { describe, expect, it } from 'vitest';
import { AppError } from './errors';
import type { AccountPort, AuthPort, ConnectionPort, SettingsPort } from './ports';
import { AuthService } from './session';

const user = { id: 1, username: 'ana', role: 'user' } as never;

function build(overrides: Partial<AuthPort> = {}) {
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
		...overrides
	};
	const accounts = { accounts: async () => [] } as unknown as AccountPort;
	const settings = { getSettings: async () => ({ locale: 'es' }) } as unknown as SettingsPort;
	return { service: new AuthService(connection, auth, accounts, settings), tokens, log };
}

describe('AuthService', () => {
	it('keeps the expiry after a resume', async () => {
		const { service } = build();
		const { session } = await service.resume('jwt', '2099-01-01T00:00:00Z', 'es');
		expect(session.expiresAt).toBe('2099-01-01T00:00:00Z');
	});

	it('rejects an MFA challenge for now with a generic error', async () => {
		const { service, tokens } = build({
			login: async () => ({ mfaRequired: true, mfaToken: 'm', mfaExpiresAt: '' })
		});
		await expect(service.login('a', 'b', 'es')).rejects.toBeInstanceOf(AppError);
		expect(tokens.at(-1)).toBeNull();
	});

	it('refresh installs the new token', async () => {
		const { service, tokens } = build();
		expect(await service.refresh()).toEqual({ token: 'new', expiresAt: '2099-02-01T00:00:00Z' });
		expect(tokens.at(-1)).toBe('new');
	});

	it('logout calls the API then forgets the token', async () => {
		const { service, tokens, log } = build();
		await service.logout();
		expect(log).toEqual(['logout']);
		expect(tokens.at(-1)).toBeNull();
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
