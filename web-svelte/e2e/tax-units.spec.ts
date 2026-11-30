import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test('everyone reads the tax unit history and fits the viewport', async ({ page }) => {
	await mockApi(page);
	await page.goto('/tax-units');
	await expect(page.getByTestId('tax-unit-current')).toContainText('43,00');
	expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
});
