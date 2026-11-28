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

test('the desktop header drops the draft tab and the create button inside the editor', async ({ page, viewport }) => {
	test.skip((viewport?.width ?? 0) < 900, 'desktop header only');
	await page.goto('/editor');
	const header = page.locator('header.nav-desktop');
	await expect(header.getByRole('link', { name: 'Configuración' })).toBeVisible();
	await expect(header.getByRole('link', { name: 'Borrador' })).toHaveCount(0);
	await expect(header.getByRole('button', { name: /Nueva nota de cobro/ })).toHaveCount(0);
});

test('an open draft keeps a tab in the desktop header outside the editor', async ({ page, viewport }) => {
	test.skip((viewport?.width ?? 0) < 1280, 'single-row header is for wide screens');
	// Leaving a dirty new draft asks to discard it, so the draft that survives navigation is an invoice being edited.
	await page.goto('/invoices');
	const row = page.locator('tbody tr', { hasText: 'F-000001' }).first();
	await row.getByRole('button', { name: 'Más acciones' }).click();
	await page.getByRole('menuitem', { name: /Editar/ }).click();
	await expect(page).toHaveURL(/\/editor/);
	const header = page.locator('header.nav-desktop');
	await expect(header.getByRole('link', { name: /Nota de cobro F-000001/ })).toHaveCount(0);

	await header.getByRole('link', { name: 'Notas', exact: true }).click();
	await expect(page).toHaveURL(/\/invoices/);
	const tab = header.getByRole('link', { name: /Nota de cobro F-000001/ });
	await expect(tab).toBeVisible();
	const create = await header.getByRole('button', { name: /Nueva nota de cobro/ }).boundingBox();
	const last = await header.getByRole('link', { name: 'Configuración' }).boundingBox();
	const tabBox = await tab.boundingBox();
	expect(last!.x + last!.width).toBeLessThanOrEqual(create!.x + 1);
	expect(tabBox!.x + tabBox!.width).toBeLessThanOrEqual(create!.x + 1);

	await tab.click();
	await expect(page).toHaveURL(/\/editor/);
	await expect(header.getByRole('link', { name: /Nota de cobro F-000001/ })).toHaveCount(0);
});
