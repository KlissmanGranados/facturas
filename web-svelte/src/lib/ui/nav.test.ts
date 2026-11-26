import { describe, expect, it } from 'vitest';
import { isLinkActive, moreGroups, sectionOf } from './nav';
import { paths } from './paths';

const hrefs = (isAdmin: boolean) => moreGroups(isAdmin).flatMap((g) => g.links.map((l) => l.href));

describe('nav', () => {
	it('keeps every secondary page reachable and hides admin pages from non-admins', () => {
		const user = hrefs(false);
		for (const href of [paths.clients, paths.taxes, paths.withholdings, paths.exports, paths.sharing, paths.settings]) {
			expect(user).toContain(href);
		}
		expect(user).not.toContain(paths.users);
		expect(user).not.toContain(paths.backups);
		expect(hrefs(true)).toEqual(expect.arrayContaining([paths.users, paths.backups]));
	});

	it('groups catalogs and administration', () => {
		const groups = moreGroups(true);
		expect(groups.find((g) => g.id === 'catalogs')?.links).toHaveLength(3);
		expect(groups.find((g) => g.id === 'administration')?.links.map((l) => l.href)).toEqual([paths.sharing, paths.users, paths.backups]);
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
