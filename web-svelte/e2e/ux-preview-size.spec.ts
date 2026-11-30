import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

const scaleOf = async (page: import('@playwright/test').Page) =>
	Number(await page.locator('#editor-preview .fit').getAttribute('data-scale'));

test('at 1920 pages use the wider shared container and the preview sheet is shown near full size', async ({ page }) => {
	await page.setViewportSize({ width: 1920, height: 1080 });
	await mockApi(page);
	await page.goto('/invoices');
	await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
	const list = (await page.locator('main#main').boundingBox())!;
	expect(list.width).toBeGreaterThanOrEqual(1400);
	await page.goto('/editor');
	await expect(page.locator('#editor-preview .sheet')).toBeVisible();
	await expect.poll(() => scaleOf(page)).toBeGreaterThanOrEqual(0.95);
});

test('at 1366 the preview sheet is shown at 85 % or more', async ({ page }) => {
	await page.setViewportSize({ width: 1366, height: 800 });
	await mockApi(page);
	await page.goto('/editor');
	await expect(page.locator('#editor-preview .sheet')).toBeVisible();
	await expect.poll(() => scaleOf(page)).toBeGreaterThanOrEqual(0.85);
});

test('the preview has no redundant caption and keeps the same sheet format', async ({ page }) => {
	await page.setViewportSize({ width: 1366, height: 800 });
	await mockApi(page);
	await page.goto('/editor');
	const preview = page.locator('#editor-preview');
	await expect(preview.locator('.sheet')).toBeVisible();
	await expect(preview).toHaveAttribute('aria-label', /vista previa/i);
	await expect(preview.getByText('vista previa de la nota')).toHaveCount(0);
	const columns = await preview.locator('.sheet .columns').evaluateAll((nodes) => nodes.map((n) => getComputedStyle(n).gridTemplateColumns.split(' ').length));
	for (const count of columns) expect(count).toBe(2);
});

test('Ampliar opens the sheet at full size in a dialog', async ({ page }) => {
	await page.setViewportSize({ width: 1280, height: 800 });
	await mockApi(page);
	await page.goto('/editor');
	await expect(page.locator('#editor-preview .sheet')).toBeVisible();
	const expand = page.getByRole('button', { name: 'Ampliar vista previa' });
	// The button lives in the page header, never over the sheet.
	const sheetBox = (await page.locator('#editor-preview .sheet').boundingBox())!;
	const expandBox = (await expand.boundingBox())!;
	expect(expandBox.y + expandBox.height).toBeLessThanOrEqual(sheetBox.y);
	await expand.click();
	const dialog = page.getByRole('dialog');
	await expect(dialog.locator('.sheet')).toBeVisible();
	const width = await dialog.locator('.sheet').evaluate((el) => (el as HTMLElement).offsetWidth);
	expect(width).toBeGreaterThanOrEqual(600);
	await page.keyboard.press('Escape');
	await expect(dialog).toHaveCount(0);
});

test('at 390 the preview mode gives the sheet the screen width and readable table headers', async ({ page }) => {
	await page.setViewportSize({ width: 390, height: 844 });
	await mockApi(page);
	await page.goto('/editor');
	await page.locator('.action-bar').getByRole('button', { name: 'Vista previa' }).click();
	const sheet = page.locator('#editor-preview .sheet');
	await expect(sheet).toBeVisible();
	const box = (await sheet.boundingBox())!;
	expect(box.width).toBeGreaterThanOrEqual(370);
	expect(box.x + box.width).toBeLessThanOrEqual(390);
	const overflow = await sheet.evaluate((el) => el.scrollWidth - el.clientWidth);
	expect(overflow).toBeLessThanOrEqual(0);
	const th = await sheet.locator('.items th').first().evaluate((el) => parseFloat(getComputedStyle(el).fontSize));
	expect(th).toBeGreaterThanOrEqual(11);
	await expect(page.getByTestId('editor-live-total')).toBeHidden();
	await page.locator('.action-bar').getByRole('button', { name: 'Editar' }).click();
	await expect(page.getByTestId('editor-live-total')).toBeVisible();
});

test('at 1366 a long line amount does not overlap the price field', async ({ page }) => {
	await page.setViewportSize({ width: 1366, height: 800 });
	await mockApi(page);
	await page.goto('/editor');
	const line = page.locator('.lines .line:not(.head)').first();
	await line.locator('[data-line="0"]').fill('Honorarios profesionales');
	await line.getByLabel('Precio unit.').fill('1100004,64');
	await line.getByLabel('Cant.').click();
	const price = (await line.getByLabel('Precio unit.').boundingBox())!;
	const amount = (await line.getByTestId('editor-line-amount').boundingBox())!;
	expect(amount.x).toBeGreaterThanOrEqual(price.x + price.width);
});
