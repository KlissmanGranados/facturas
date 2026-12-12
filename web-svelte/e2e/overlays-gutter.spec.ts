import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

// Headless Chromium hides scrollbars by default; this file keeps the real ones, as a desktop browser has.
test.use({ launchOptions: { ignoreDefaultArgs: ['--hide-scrollbars'] } });

test('the layout width does not change when an overlay locks the scroll', async ({ page }, info) => {
	test.skip(info.project.name !== '768', 'a desktop-width window narrower than 900px');
	await mockApi(page);
	await page.goto('/invoices');
	await expect(page.getByText('F-000001').first()).toBeVisible();
	await page.evaluate(() => (document.body.style.minHeight = '4000px'));
	const width = () => page.evaluate(() => document.body.getBoundingClientRect().width);
	const before = { client: await width(), ...(await page.evaluate(() => ({ root: document.documentElement.clientWidth, inner: window.innerWidth }))) };
	// The layout width is the body's: the root's clientWidth also counts a reserved gutter as page.
	// The scrollbar is real here (otherwise the check proves nothing).
	expect(before.inner).toBeGreaterThan(before.root);

	await page.getByText('F-000001').first().click();
	await expect(page.getByRole('dialog')).toBeVisible();
	expect(await width()).toBe(before.client);

	await page.keyboard.press('Escape');
	await expect(page.getByRole('dialog')).toHaveCount(0);
	expect(await width()).toBe(before.client);
});
