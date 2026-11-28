import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test.describe('paid status wording by direction', () => {
	test('a paid collection note reads Cobrada and never Pagada', async ({ page }) => {
		await mockApi(page);
		await page.goto('/invoices');
		await expect(page.getByText('Cobrada').first()).toBeVisible();
		await expect(page.getByText('Pagada', { exact: true })).toHaveCount(0);
	});

	test('a paid payment note keeps Pagada', async ({ page }) => {
		await mockApi(page);
		await page.goto('/payables');
		await expect(page.getByText('Pagada', { exact: true }).first()).toBeVisible();
		await expect(page.getByText('Cobrada', { exact: true })).toHaveCount(0);
	});
});

test('the editor totals never show a negative zero', async ({ page }) => {
	await mockApi(page);
	await page.goto('/editor');
	await expect(page.getByText('-Bs. 0,00')).toHaveCount(0);
	await expect(page.getByText('-$0,00')).toHaveCount(0);
});
