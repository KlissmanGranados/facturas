import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test('at 1280 the preview collapses, the form widens and the choice survives a reload', async ({ page }) => {
	await page.setViewportSize({ width: 1280, height: 900 });
	await mockApi(page);
	await page.goto('/editor');
	const form = page.locator('.panes .form');
	const preview = page.locator('#editor-preview');
	await expect(preview).toBeVisible();
	const before = (await form.boundingBox())!.width;
	await page.getByTestId('preview-collapse').click();
	await expect(preview).toBeHidden();
	await expect.poll(async () => (await form.boundingBox())!.width).toBeGreaterThan(before + 100);
	await page.reload();
	await expect(page.locator('.panes .form')).toBeVisible();
	await expect(page.locator('#editor-preview')).toBeHidden();
	await page.getByTestId('preview-collapse').click();
	await expect(page.locator('#editor-preview')).toBeVisible();
});

test('at 360 an item line gives the price more room than the quantity and a 44 px remove button', async ({ page }) => {
	await page.setViewportSize({ width: 360, height: 800 });
	await mockApi(page);
	await page.goto('/editor');
	const line = page.locator('.lines .line:not(.head)').first();
	await expect(line).toBeVisible();
	const quantity = await line.getByLabel('Cant.').boundingBox();
	const price = await line.getByLabel('Precio unit.').boundingBox();
	expect(quantity!.width).toBeLessThan(price!.width);
	const remove = await line.getByRole('button', { name: 'Quitar línea' }).boundingBox();
	expect(remove!.width).toBeGreaterThanOrEqual(44);
	expect(remove!.height).toBeGreaterThanOrEqual(44);
	const scroll = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
	expect(scroll).toBeLessThanOrEqual(0);
});

test('at 360 the live total follows the first price and the save button flags unsaved changes', async ({ page }) => {
	await page.setViewportSize({ width: 360, height: 800 });
	await mockApi(page);
	await page.goto('/editor');
	const live = page.getByTestId('editor-live-total');
	await expect(live).toHaveAttribute('aria-live', 'polite');
	await expect(live).toContainText('0,00');
	await expect(page.getByTestId('save-unsaved-dot')).toHaveCount(0);
	const line = page.locator('.lines .line:not(.head)').first();
	// Lines without a description are not billable, so the total only counts once the line is described.
	await line.locator('input.input').first().fill('Servicio');
	const price = line.getByLabel('Precio unit.');
	await price.fill('150');
	await price.blur();
	await expect(live).toHaveText(/Total.*[1-9]/);
	await expect(page.getByTestId('save-unsaved-dot')).toBeVisible();
});
