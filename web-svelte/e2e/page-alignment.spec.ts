import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

// Headless Chromium hides scrollbars; real browsers show them, and only on long pages.
test.use({ launchOptions: { ignoreDefaultArgs: ['--hide-scrollbars'] } });

test('pages of any length share the same container left edge', async ({ page, viewport }) => {
	test.skip((viewport?.width ?? 0) < 1200, 'the centered container only matters on wide screens');
	await mockApi(page);
	const edges: number[] = [];
	for (const route of ['/clients', '/banks', '/settings', '/sharing', '/taxes']) {
		await page.goto(route);
		await expect(page.locator('.page').first()).toBeVisible();
		edges.push((await page.locator('.page').first().boundingBox())!.x);
	}
	expect(new Set(edges.map(Math.round)).size).toBe(1);
});
