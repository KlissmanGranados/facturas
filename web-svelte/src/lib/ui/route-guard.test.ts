import { describe, expect, it } from 'vitest';
import { homeFor, isAdminOnlyPath, isBusinessPath, routeGuard, type GuardInput } from './route-guard';
import { paths } from './paths';

const out = (pathname: string, needsSetup: boolean | null = false): GuardInput => ({ signedIn: false, needsSetup, context: 'business', canAdmin: false, pathname });
const user = (pathname: string, over: Partial<GuardInput> = {}): GuardInput => ({ signedIn: true, needsSetup: false, context: 'business', canAdmin: false, pathname, ...over });

describe('routeGuard: signed out and first-run setup', () => {
	it('sends everything to the setup page while no administrator exists', () => {
		expect(routeGuard(out(paths.login, true))).toEqual({ kind: 'redirect', to: paths.setup });
		expect(routeGuard(out(paths.home, true))).toEqual({ kind: 'redirect', to: paths.setup });
		expect(routeGuard(out(paths.setup, true))).toEqual({ kind: 'allow' });
	});

	it('redirects /setup to the login once the setup is done or unknown', () => {
		expect(routeGuard(out(paths.setup, false))).toEqual({ kind: 'redirect', to: paths.login });
		expect(routeGuard(out(paths.setup, null))).toEqual({ kind: 'redirect', to: paths.login });
		expect(routeGuard(out(paths.login, false))).toEqual({ kind: 'allow' });
		expect(routeGuard(out(paths.invoices, false))).toEqual({ kind: 'redirect', to: paths.login });
	});
});

describe('routeGuard: signed in', () => {
	it('keeps a normal user on business pages and off the admin pages', () => {
		expect(routeGuard(user(paths.clients))).toEqual({ kind: 'allow' });
		expect(routeGuard(user(paths.users))).toEqual({ kind: 'allow' });
	});

	it('opens Administration when an admin-granted user asks for an admin page from their account', () => {
		expect(routeGuard(user(paths.backups, { canAdmin: true }))).toEqual({ kind: 'enter-admin' });
		expect(routeGuard(user(paths.systemMail, { canAdmin: true }))).toEqual({ kind: 'enter-admin' });
		expect(routeGuard(user(paths.taxUnits, { canAdmin: true }))).toEqual({ kind: 'allow' });
		expect(routeGuard(user(paths.settings, { canAdmin: true }))).toEqual({ kind: 'allow' });
	});

	it('redirects business pages to the Administration home while in Administration', () => {
		for (const path of [paths.home, paths.invoices, paths.editor, paths.banks, paths.pockets, paths.sharing, paths.clients]) {
			expect(routeGuard(user(path, { context: 'admin', canAdmin: true }))).toEqual({ kind: 'redirect', to: paths.users });
		}
		for (const path of [paths.users, paths.backups, paths.bankSync, paths.taxUnits, paths.systemMail, paths.settings]) {
			expect(routeGuard(user(path, { context: 'admin', canAdmin: true }))).toEqual({ kind: 'allow' });
		}
	});

	it('leaves the auth pages for the context home when signed in', () => {
		expect(routeGuard(user(paths.login))).toEqual({ kind: 'redirect', to: paths.home });
		expect(routeGuard(user(paths.setup, { context: 'admin', canAdmin: true }))).toEqual({ kind: 'redirect', to: paths.users });
	});
});

describe('route classes', () => {
	it('classifies paths by prefix, not by substring', () => {
		expect(isAdminOnlyPath('/bank-sync')).toBe(true);
		expect(isBusinessPath('/bank-sync')).toBe(false);
		expect(isBusinessPath('/banks/1')).toBe(true);
		expect(isBusinessPath('/banksy')).toBe(false);
		expect(homeFor('admin')).toBe(paths.users);
		expect(homeFor('business')).toBe(paths.home);
	});
});
