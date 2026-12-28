import { describe, expect, it } from 'vitest';
import type { AppContext } from '#lib/domain';
import { adminLinks, bottomNavItem, createMenuOptions, createOptionsOrdered, parseCreateOption, desktopNavSection, hidesBottomNav, hidesCreateAction, isLinkActive, moreGroups, sectionOf, showsDraftTab } from './nav';
import { paths } from './paths';

const hrefs = (context: AppContext) => moreGroups(context).flatMap((g) => g.links.map((l) => l.href));

describe('nav', () => {
	it('keeps every business page reachable in a business account and hides every admin page there', () => {
		const business = hrefs('business');
		for (const href of [paths.clients, paths.taxes, paths.withholdings, paths.pockets, paths.exports, paths.sharing, paths.taxUnits, paths.settings]) {
			expect(business).toContain(href);
		}
		for (const href of [paths.users, paths.backups, paths.bankSync, paths.systemMail]) expect(business).not.toContain(href);
	});

	it('shows only the system pages (and Settings) in Administration', () => {
		expect(hrefs('admin')).toEqual([paths.users, paths.backups, paths.bankSync, paths.taxUnits, paths.systemMail, paths.settings]);
		expect(adminLinks().map((l) => l.href)).toEqual([paths.users, paths.backups, paths.bankSync, paths.taxUnits, paths.systemMail]);
	});

	it('groups catalogs and administration', () => {
		const groups = moreGroups('admin');
		expect(moreGroups('business').find((g) => g.id === 'catalogs')?.links).toHaveLength(4);
		expect(groups.find((g) => g.id === 'administration')?.links.map((l) => l.href)).toEqual([paths.users, paths.backups, paths.bankSync, paths.taxUnits, paths.systemMail]);
	});

	it('gives Exportaciones a group heading of its own, apart from the link label', () => {
		const exports = moreGroups('business').find((g) => g.id === 'exports');
		expect(exports?.labelKey).toBe('nav.reports');
		expect(exports?.links.map((l) => l.labelKey)).toEqual(['nav.exports']);
	});

	it('keeps the business Administration group to the single Compartir link, so it renders as a direct link', () => {
		expect(moreGroups('business').find((g) => g.id === 'administration')?.links.map((l) => l.href)).toEqual([paths.sharing]);
	});

	it('maps routes to sections', () => {
		expect(sectionOf('/')).toBe('home');
		expect(sectionOf('/invoices')).toBe('invoices');
		expect(sectionOf('/payables')).toBe('invoices');
		expect(sectionOf('/editor')).toBe('invoices');
		expect(sectionOf('/banks')).toBe('banks');
		expect(sectionOf('/clients')).toBe('more');
		expect(sectionOf('/banksy')).toBe('more');
	});

	it('matches links ignoring the query and treating home exactly', () => {
		expect(isLinkActive('/editor', '/editor?direction=received')).toBe(true);
		expect(isLinkActive('/clients', '/')).toBe(false);
		expect(isLinkActive('/', '/')).toBe(true);
	});
});

describe('bottom nav active item', () => {
	it('highlights New on a new invoice and Invoices when editing one', () => {
		expect(bottomNavItem(paths.editor, false)).toBe('new');
		expect(bottomNavItem(paths.editor, true)).toBe('invoices');
	});

	it('follows the section elsewhere', () => {
		expect(bottomNavItem(paths.home, false)).toBe('home');
		expect(bottomNavItem(paths.invoices, false)).toBe('invoices');
		expect(bottomNavItem(paths.payables, true)).toBe('invoices');
		expect(bottomNavItem(paths.banks, false)).toBe('banks');
		expect(bottomNavItem(paths.settings, false)).toBe('more');
	});

	it('hides the bottom nav only on the editor route', () => {
		expect(hidesBottomNav(paths.editor)).toBe(true);
		expect(hidesBottomNav(paths.invoices)).toBe(false);
		expect(hidesBottomNav(paths.home)).toBe(false);
	});
});

describe('desktop nav', () => {
	it('keeps Invoices highlighted while editing an existing invoice and none on a new draft', () => {
		expect(desktopNavSection(paths.editor, true)).toBe('invoices');
		expect(desktopNavSection(paths.editor, false)).toBeNull();
	});

	it('follows the section elsewhere', () => {
		expect(desktopNavSection(paths.invoices, false)).toBe('invoices');
		expect(desktopNavSection(paths.home, true)).toBe('home');
		expect(desktopNavSection(paths.settings, false)).toBe('more');
	});

	it('hides the header create action only on the editor route', () => {
		expect(hidesCreateAction(paths.editor)).toBe(true);
		expect(hidesCreateAction(paths.invoices)).toBe(false);
		expect(hidesCreateAction(paths.home)).toBe(false);
	});
});

describe('showsDraftTab', () => {
	it('hides the draft tab on editor routes', () => {
		expect(showsDraftTab(paths.editor, true)).toBe(false);
	});

	it('shows the way back to the draft on any other route', () => {
		expect(showsDraftTab(paths.home, true)).toBe(true);
		expect(showsDraftTab(paths.invoices, true)).toBe(true);
	});

	it('hides the tab when there is no draft', () => {
		expect(showsDraftTab(paths.home, false)).toBe(false);
		expect(showsDraftTab(paths.editor, false)).toBe(false);
	});
});

describe('create options', () => {
	it('lists the receivable first by default and the last used one first otherwise', () => {
		expect(createOptionsOrdered(null)).toEqual(['receivable', 'payable']);
		expect(createOptionsOrdered('receivable')).toEqual(['receivable', 'payable']);
		expect(createOptionsOrdered('payable')).toEqual(['payable', 'receivable']);
	});

	it('ignores a stored value that is not an option', () => {
		expect(parseCreateOption('payable')).toBe('payable');
		expect(parseCreateOption('receivable')).toBe('receivable');
		expect(parseCreateOption('nope')).toBeNull();
		expect(parseCreateOption(null)).toBeNull();
	});
});

describe('createMenuOptions', () => {
	it('lists the notes (last used first) and then the client, for the desktop menu and the phone sheet alike', () => {
		expect(createMenuOptions()).toEqual(['receivable', 'payable', 'client']);
		expect(createMenuOptions('payable')).toEqual(['payable', 'receivable', 'client']);
	});
});
