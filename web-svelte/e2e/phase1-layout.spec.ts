import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

test.describe('dashboard recent invoices', () => {
	for (const width of [1024, 1280, 1440]) {
		test(`table fits its card without sideways scroll at ${width}px`, async ({ page, viewport }) => {
			test.skip((viewport?.width ?? 0) < 900, 'table layout is a desktop concern');
			await page.setViewportSize({ width, height: 900 });
			await page.goto('/');
			const card = page.locator('section.card', { has: page.getByRole('heading', { name: /Últimas notas de cobro/ }) });
			const wrap = card.locator('.table-wrap');
			await expect(wrap).toBeVisible();
			await page.waitForLoadState('networkidle');
			const metrics = await wrap.evaluate((node) => ({ scroll: node.scrollWidth, client: node.clientWidth }));
			expect(metrics.scroll, `scrollWidth ${metrics.scroll} > clientWidth ${metrics.client}`).toBeLessThanOrEqual(metrics.client);

			const box = (await wrap.boundingBox())!;
			const cells = card.locator('tbody td:last-child');
			const count = await cells.count();
			expect(count).toBeGreaterThan(0);
			for (let i = 0; i < count; i++) {
				const cell = (await cells.nth(i).boundingBox())!;
				expect(cell.x + cell.width).toBeLessThanOrEqual(box.x + box.width + 1);
				const text = cells.nth(i).locator('.total-main');
				const inner = await text.evaluate((node) => node.scrollWidth <= node.clientWidth + 1);
				expect(inner).toBe(true);
			}
		});
	}
});

test.describe('editor chrome on phones', () => {
	test.beforeEach(({ viewport }) => {
		test.skip((viewport?.width ?? 0) >= 900, 'bottom nav is a <900px feature');
	});

	test('the bottom nav is hidden and the action bar sits at the bottom', async ({ page, viewport }) => {
		await page.goto('/editor');
		const actionBar = page.locator('.action-bar');
		await expect(actionBar).toBeVisible();
		await expect(page.locator('nav.bottom-nav')).toBeHidden();
		const box = (await actionBar.boundingBox())!;
		expect(box.y + box.height).toBeGreaterThanOrEqual(viewport!.height - 1);
	});

	test('the bottom nav is still there on other routes', async ({ page }) => {
		await page.goto('/invoices');
		await expect(page.locator('nav.bottom-nav')).toBeVisible();
	});

	test('the new-invoice route never highlights Notas where the nav shows', async ({ page }) => {
		await page.goto('/editor');
		const current = page.locator('nav.bottom-nav a[aria-current="page"]:visible');
		await expect(current).toHaveCount(0);
	});
});
