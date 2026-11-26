import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

test.describe('phones', () => {
	test.skip(({ viewport }) => (viewport?.width ?? 0) >= 900, 'bottom bar is a <900px feature');

	test('bottom nav replaces the desktop tabs and More opens a sheet', async ({ page }) => {
		await page.goto('/');
		const bottom = page.locator('nav.bottom-nav');
		await expect(bottom).toBeVisible();
		await expect(page.locator('header.nav-desktop')).toBeHidden();

		await bottom.getByRole('button', { name: 'Más' }).click();
		const sheet = page.getByRole('dialog', { name: 'Más opciones' });
		await expect(sheet).toBeVisible();
		await page.keyboard.press('Escape');
		await expect(sheet).toBeHidden();

		await bottom.getByRole('button', { name: 'Más' }).click();
		await sheet.getByRole('link', { name: 'Clientes' }).click();
		await expect(page).toHaveURL(/\/clients$/);
		await expect(sheet).toBeHidden();
	});
});

test.describe('desktop', () => {
	test.skip(({ viewport }) => (viewport?.width ?? 0) < 1280, 'single-row header is for wide screens');

	test('no bottom nav and a single-row header', async ({ page }) => {
		await page.goto('/');
		await expect(page.locator('header.nav-desktop')).toBeVisible();
		await expect(page.locator('nav.bottom-nav')).toBeHidden();
		const box = await page.locator('header.nav-desktop').boundingBox();
		expect(box?.height ?? 999).toBeLessThanOrEqual(64);
	});
});

test('every header tab stays inside the header while the draft tab is shown', async ({ page, viewport }) => {
	test.skip((viewport?.width ?? 0) < 900, 'desktop header only');
	await page.goto('/editor');
	const header = page.locator('header.nav-desktop');
	await expect(header.getByRole('link', { name: 'Borrador' })).toBeVisible();
	const create = await header.getByRole('button', { name: /Crear factura/ }).boundingBox();
	const last = await header.getByRole('link', { name: 'Configuración' }).boundingBox();
	// Settings (the last tab) must end before the "create invoice" button starts.
	expect(last!.x + last!.width).toBeLessThanOrEqual(create!.x + 1);
});
