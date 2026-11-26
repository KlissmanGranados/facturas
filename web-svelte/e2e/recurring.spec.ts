import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test('automatic invoicing dialog fits every viewport and explains the disabled auto-send', async ({ page }) => {
	await mockApi(page);
	await page.goto('/clients');
	await page.getByTestId('client-recurring').first().click();

	const dialog = page.getByRole('dialog');
	await expect(dialog).toBeVisible();
	await expect(dialog.getByText('Mensual, día 31 a las 09:00')).toBeVisible();
	await expect(dialog.getByText('CC: 1 · CCO: 0')).toBeVisible();
	// The client has no billing email: the switch is off and says why.
	await expect(dialog.getByTestId('recurring-auto-send')).toBeDisabled();
	await expect(dialog.getByText(/no tiene correo de facturación/)).toBeVisible();

	await dialog.getByRole('button', { name: 'Historial' }).click();
	await expect(dialog.getByTestId('recurring-history')).toBeVisible();

	expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
	expect(await dialog.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);
});

test('template form opens with the shared invoice editor cards and no horizontal overflow', async ({ page }) => {
	await mockApi(page);
	await page.goto('/clients');
	await page.getByTestId('client-recurring').first().click();
	await page.getByTestId('recurring-new').click();

	const dialog = page.getByRole('dialog');
	await expect(dialog.getByLabel('Nombre de la plantilla')).toBeVisible();
	await expect(dialog.getByLabel('CC', { exact: true })).toBeVisible();
	await expect(dialog.getByLabel('CCO', { exact: true })).toBeVisible();
	await dialog.getByLabel('CC', { exact: true }).fill('bien@x.com, mal');
	await expect(dialog.getByText('Correo no válido: mal')).toBeVisible();
	await expect(dialog.getByText('Los días 29, 30 y 31')).toBeVisible();
	await expect(dialog.getByRole('button', { name: /Agregar renglón|Agregar línea/ }).first()).toBeVisible();
	expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
	expect(await dialog.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);
});
