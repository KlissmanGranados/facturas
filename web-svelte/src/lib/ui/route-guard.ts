import type { AppContext } from '#lib/domain';
import { paths } from './paths';

export interface GuardInput {
	signedIn: boolean;
	/** `null` while unknown (not asked yet or the server was unreachable). */
	needsSetup: boolean | null;
	context: AppContext;
	canAdmin: boolean;
	pathname: string;
}

/** What to do with the current route: keep it, go elsewhere, or open Administration (an admin page was requested). */
export type Guard = { kind: 'allow' } | { kind: 'redirect'; to: string } | { kind: 'enter-admin' };

const ALLOW: Guard = { kind: 'allow' };
const startsWith = (pathname: string, base: string) => pathname === base || pathname.startsWith(`${base}/`);

/** Pages that only exist in Administration. */
const ADMIN_ONLY = [paths.users, paths.backups, paths.bankSync, paths.systemMail];
/** Pages that work on a business account's data. */
const BUSINESS_ONLY = [paths.invoices, paths.payables, paths.editor, paths.exports, paths.clients, paths.taxes, paths.withholdings, paths.sharing, paths.banks, paths.pockets];

export const isAdminOnlyPath = (pathname: string) => ADMIN_ONLY.some((base) => startsWith(pathname, base));
export const isBusinessPath = (pathname: string) => pathname === paths.home || BUSINESS_ONLY.some((base) => startsWith(pathname, base));

/** The first page of a context. */
export const homeFor = (context: AppContext): string => (context === 'admin' ? paths.users : paths.home);

/**
 * The single routing rule of the app: signed-out users only see login (or the first-run setup while no administrator
 * exists); Administration never shows business pages; opening an admin page from a business context switches to
 * Administration for users who may. Settings and the tax unit history belong to both.
 */
export function routeGuard(input: GuardInput): Guard {
	const { pathname } = input;
	if (!input.signedIn) {
		if (input.needsSetup === true) return pathname === paths.setup ? ALLOW : { kind: 'redirect', to: paths.setup };
		return pathname === paths.login ? ALLOW : { kind: 'redirect', to: paths.login };
	}
	if (pathname === paths.login || pathname === paths.setup) return { kind: 'redirect', to: homeFor(input.context) };
	if (input.context === 'admin') return isBusinessPath(pathname) ? { kind: 'redirect', to: homeFor('admin') } : ALLOW;
	if (isAdminOnlyPath(pathname) && input.canAdmin) return { kind: 'enter-admin' };
	return ALLOW;
}
