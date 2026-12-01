import { paths } from './paths';

/** Translation keys are literal so the catalog test can see them. */
export type NavLabelKey =
	| 'nav.clients'
	| 'nav.taxes'
	| 'nav.withholdings'
	| 'nav.exports'
	| 'nav.sharing'
	| 'nav.tax_units'
	| 'nav.users'
	| 'nav.backups'
	| 'nav.bank_sync'
	| 'nav.settings'
	| 'nav.catalogs'
	| 'nav.reports'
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

/** The grouped links behind "More" (mobile sheet) and the desktop menus; everyone sees the tax unit history (under Data, so a non-admin's Administration stays the single "Compartir" link); Users, Backups and Bank sync are admin-only. */
export function moreGroups(isAdmin: boolean): NavGroupDef[] {
	const administration: NavLink[] = [{ labelKey: 'nav.sharing', href: paths.sharing }];
	if (isAdmin) administration.push({ labelKey: 'nav.users', href: paths.users }, { labelKey: 'nav.backups', href: paths.backups }, { labelKey: 'nav.bank_sync', href: paths.bankSync });
	return [
		{
			id: 'catalogs',
			labelKey: 'nav.catalogs',
			links: [
				{ labelKey: 'nav.clients', href: paths.clients },
				{ labelKey: 'nav.taxes', href: paths.taxes },
				{ labelKey: 'nav.withholdings', href: paths.withholdings },
				{ labelKey: 'nav.tax_units', href: paths.taxUnits }
			]
		},
		{ id: 'exports', labelKey: 'nav.reports', links: [{ labelKey: 'nav.exports', href: paths.exports }] },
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

export type BottomNavItem = 'home' | 'invoices' | 'new' | 'banks' | 'more';

/** The mobile editor owns the bottom of the screen with its own action bar, so the bottom nav steps aside. */
export function hidesBottomNav(pathname: string): boolean {
	return startsWithPath(pathname, paths.editor);
}

/** The bottom-nav item to highlight: a new invoice lights "New", an existing one stays under "Invoices". */
export function bottomNavItem(pathname: string, editingExisting: boolean): BottomNavItem {
	if (startsWithPath(pathname, paths.editor) && !editingExisting) return 'new';
	return sectionOf(pathname);
}

/**
 * The section lit in the desktop header. Desktop has no "New" tab, so a new draft lights none, while an
 * existing invoice being edited stays under Invoices (the same rule as the bottom nav).
 */
export function desktopNavSection(pathname: string, editingExisting: boolean): Section | null {
	if (startsWithPath(pathname, paths.editor) && !editingExisting) return null;
	return sectionOf(pathname);
}

/** The editor has its own save and cancel actions, so the header "Create invoice" button steps aside. */
export function hidesCreateAction(pathname: string): boolean {
	return startsWithPath(pathname, paths.editor);
}

/** The desktop header offers the way back to an unsaved draft everywhere except inside the editor itself. */
export function showsDraftTab(pathname: string, hasDraft: boolean): boolean {
	return hasDraft && !startsWithPath(pathname, paths.editor);
}

export type CreateOption = 'receivable' | 'payable';

const CREATE_OPTIONS: CreateOption[] = ['receivable', 'payable'];

/** A stored last-used create option, or null when it is missing or unknown. */
export function parseCreateOption(value: string | null): CreateOption | null {
	return CREATE_OPTIONS.find((option) => option === value) ?? null;
}

/** The phone "New" sheet options with the last used one first (receivable by default). */
export function createOptionsOrdered(last: CreateOption | null): CreateOption[] {
	return last === 'payable' ? ['payable', 'receivable'] : [...CREATE_OPTIONS];
}

/** Everything the "New" entry creates, on desktop (menu) and phones (sheet) alike. */
export type CreateMenuOption = CreateOption | 'client';

/** The "New" options: the notes (last used one first on request), then the client. */
export function createMenuOptions(last: CreateOption | null = null): CreateMenuOption[] {
	return [...createOptionsOrdered(last), 'client'];
}
