import { describe, expect, it, vi } from 'vitest';
import { emptySetup, type User } from '#lib/domain';
import { SetupService, SystemMailService, UserService, AccountService } from './services';
import type { AccountPort, SetupPort, SystemMailPort, UserPort } from './ports';

describe('SetupService', () => {
	it('reports whether the setup is needed and treats an unreachable server as done', async () => {
		const port = { setupNeeded: vi.fn(async () => true), createFirstAdmin: vi.fn() } as unknown as SetupPort;
		expect(await new SetupService(port).needed()).toBe(true);
		const down = { setupNeeded: vi.fn(async () => Promise.reject(new Error('offline'))) } as unknown as SetupPort;
		expect(await new SetupService(down).needed()).toBe(false);
	});

	it('creates the first administrator from the draft', async () => {
		const createFirstAdmin = vi.fn(async () => ({ id: 1 }) as User);
		const draft = { ...emptySetup(), token: 'tk', username: 'root' };
		await new SetupService({ setupNeeded: async () => true, createFirstAdmin }).create(draft);
		expect(createFirstAdmin).toHaveBeenCalledWith(draft);
	});
});

describe('UserService and AccountService', () => {
	it('forwards the admin actions', async () => {
		const port = { setUserDisabled: vi.fn(), setUserPassword: vi.fn(), setUserAdmin: vi.fn() } as unknown as UserPort;
		const service = new UserService(port);
		await service.setDisabled(3, true);
		await service.setPassword(3, 'secret-pass');
		await service.setAdmin(3, false);
		expect(port.setUserDisabled).toHaveBeenCalledWith(3, true);
		expect(port.setUserPassword).toHaveBeenCalledWith(3, 'secret-pass');
		expect(port.setUserAdmin).toHaveBeenCalledWith(3, false);
	});

	it('scopes grants to the own account by default, trims the username and defaults to read', async () => {
		const port = { grants: vi.fn(), grant: vi.fn(), setGrantLevel: vi.fn(), revoke: vi.fn() } as unknown as AccountPort;
		const service = new AccountService(port);
		await service.grants();
		await service.grant(' ana ');
		await service.grant('luis', 'full', 7);
		await service.setLevel(4, 'full', 7);
		await service.revoke(4);
		expect(port.grants).toHaveBeenCalledWith(null);
		expect(port.grant).toHaveBeenNthCalledWith(1, null, 'ana', 'read');
		expect(port.grant).toHaveBeenNthCalledWith(2, 7, 'luis', 'full');
		expect(port.setGrantLevel).toHaveBeenCalledWith(7, 4, 'full');
		expect(port.revoke).toHaveBeenCalledWith(null, 4);
	});
});

describe('SystemMailService', () => {
	it('tests with the form values instead of the saved ones', async () => {
		const port = { sendSystemMailTest: vi.fn(async () => {}) } as unknown as SystemMailPort;
		const draft = { host: 'h', port: 25, tls: 'none', username: '', fromEmail: 'a@b.co', fromName: '', enabled: true } as const;
		await new SystemMailService(port).test('x@y.co', draft, { password: 'p', clear: false });
		expect(port.sendSystemMailTest).toHaveBeenCalledWith('x@y.co', { draft, secret: { password: 'p', clear: false } });
	});
});
