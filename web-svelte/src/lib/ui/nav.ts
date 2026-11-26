import { paths } from './paths';

/** Translation keys are literal so the catalog test can see them. */
export type NavLabelKey =
	| 'nav.clients'
	| 'nav.taxes'
	| 'nav.withholdings'
	| 'nav.exports'
	| 'nav.sharing'
	| 'nav.users'
	| 'nav.backups'
	| 'nav.settings'
	| 'nav.catalogs'
	| 'nav.administration';

export interface NavLink {
	labelKey: NavLabelKey;
	href: string;
}

export interface NavGroupDef {
	id: 'catalogs' | 'exports' | 'administration' | 'settings';
	labelKey: NavLabelKey;
	links: NavLink[];
}

/** The grouped links behind "More" (mobile sheet) and the desktop menus; Users and Backups are admin-only. */
export function moreGroups(isAdmin: boolean): NavGroupDef[] {
	const administration: NavLink[] = [{ labelKey: 'nav.sharing', href: paths.sharing }];
	if (isAdmin) administration.push({ labelKey: 'nav.users', href: paths.users }, { labelKey: 'nav.backups', href: paths.backups });
	return [
		{
			id: 'catalogs',
			labelKey: 'nav.catalogs',
			links: [
				{ labelKey: 'nav.clients', href: paths.clients },
				{ labelKey: 'nav.taxes', href: paths.taxes },
				{ labelKey: 'nav.withholdings', href: paths.withholdings }
			]
		},
		{ id: 'exports', labelKey: 'nav.exports', links: [{ labelKey: 'nav.exports', href: paths.exports }] },
		{ id: 'administration', labelKey: 'nav.administration', links: administration },
		{ id: 'settings', labelKey: 'nav.settings', links: [{ labelKey: 'nav.settings', href: paths.settings }] }
	];
}

export type Section = 'home' | 'invoices' | 'banks' | 'more';

const startsWithPath = (pathname: string, base: string) => pathname === base || pathname.startsWith(`${base}/`);

/** The primary section a route belongs to (the editor counts as Invoices); everything else is "More". */
export function sectionOf(pathname: string): Section {
	if (pathname === paths.home) return 'home';
	if ([paths.invoices, paths.payables, paths.editor].some((base) => startsWithPath(pathname, base))) return 'invoices';
	if (startsWithPath(pathname, paths.banks)) return 'banks';
	return 'more';
}

/** Whether a link points at the current route. */
export function isLinkActive(pathname: string, href: string): boolean {
	const base = href.split('?')[0];
	return base === paths.home ? pathname === base : startsWithPath(pathname, base);
}
