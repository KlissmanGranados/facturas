import { expect, test, type Page } from '@playwright/test';
import { mockApi, mockSignedOut } from './fixtures/session';

const ROUTES = ['/', '/invoices', '/payables', '/editor', '/clients', '/taxes', '/withholdings', '/banks', '/pockets', '/pockets?id=1', '/exports', '/sharing', '/users', '/tax-units', '/backups', '/bank-sync', '/settings', '/login'];

const shotName = (route: string) => (route === '/' ? 'home' : route.slice(1).replace(/[^a-z-]+/g, '-'));

async function settle(page: Page, route: string) {
	if (route === '/login') await expect(page.locator('input').first()).toBeVisible();
	else await expect(page.locator('main')).toBeVisible();
	await page.waitForLoadState('networkidle');
	// Let the list/cards of the view render before measuring.
	await page.waitForTimeout(300);
}

test.describe('no horizontal page overflow', () => {
	for (const route of ROUTES) {
		test(`${route}`, async ({ page }, testInfo) => {
			if (route === '/login') await mockSignedOut(page);
			else await mockApi(page);
			await page.goto(route);
			await settle(page, route);

			const metrics = await page.evaluate(() => ({ scroll: document.documentElement.scrollWidth, inner: window.innerWidth }));
			await page.screenshot({ path: `e2e/screenshots/${testInfo.project.name}/${shotName(route)}.png`, fullPage: true });
			expect(metrics.scroll, `scrollWidth ${metrics.scroll} > innerWidth ${metrics.inner}`).toBeLessThanOrEqual(metrics.inner);
		});
	}
});
