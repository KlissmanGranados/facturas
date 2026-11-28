import { expect, test } from '@playwright/test';
import { RECURRING } from './fixtures/data';
import { mockApi } from './fixtures/session';

test('automatic invoicing dialog fits every viewport and explains the disabled auto-send', async ({ page }) => {
	await mockApi(page);
	await page.goto('/clients');
	await page.getByTestId('client-recurring').first().click();

	const dialog = page.getByRole('dialog');
	await expect(dialog).toBeVisible();
	await expect(dialog.getByText('Mensual, día 31 a las 09:00')).toBeVisible();
	await expect(dialog.getByText('CC: 1 · CCO: 0')).toBeVisible();
	await expect(dialog.getByTestId('recurring-amounts-summary')).toHaveText('100,00 USD → VES');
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

test('base-currency form relabels the currencies, previews the conversion and blocks equal currencies', async ({ page }) => {
	await mockApi(page);
	await page.route('**/exchange-rates/suggestion*', (route) =>
		route.fulfill({
			json: { available: true, rate: 40, source: 'BCV', source_url: 'https://example.com', fetched_at: '2026-11-26T12:00:00Z', age_seconds: 60, stale: false }
		})
	);
	await page.goto('/clients');
	await page.getByTestId('client-recurring').first().click();
	await page.getByTestId('recurring-new').click();

	const dialog = page.getByRole('dialog');
	await dialog.getByLabel('En una moneda base y convertir al generar').check();
	await expect(dialog.getByText('Moneda base (en la que fijas los montos)')).toBeVisible();
	await expect(dialog.getByText('Moneda de la factura (definitiva)')).toBeVisible();

	await dialog.locator('#recurring-rate-currency').selectOption('USD');
	await dialog.locator('#recurring-currency').selectOption('VES');
	await dialog.getByLabel('Descripción').first().fill('Servicio mensual');
	await dialog.getByLabel('Precio unit.').first().fill('1200');
	// 1200 USD x 40 = 48.000,00 plus the default 16 % tax.
	await expect(dialog.getByTestId('recurring-preview')).toContainText('55.680,00');
	await expect(dialog.getByTestId('recurring-preview')).toContainText('1 USD = 40,00');
	await expect(dialog.getByTestId('recurring-base-same')).toHaveCount(0);

	await dialog.locator('#recurring-currency').selectOption('USD');
	await expect(dialog.getByTestId('recurring-base-same')).toBeVisible();
	await expect(dialog.getByRole('button', { name: 'Guardar plantilla' })).toBeDisabled();

	expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
	expect(await dialog.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);
});

test('run history shows the rate a run used', async ({ page }) => {
	await mockApi(page);
	await page.goto('/clients');
	await page.getByTestId('client-recurring').first().click();
	const dialog = page.getByRole('dialog');
	await dialog.getByRole('button', { name: 'Historial' }).click();
	await expect(dialog.getByTestId('recurring-run-rate')).toHaveText('Tasa: 1 USD = 40,00 Bs');
});

test('a non-fiscal template is created with fiscal:false and shows the No fiscal badge', async ({ page }) => {
	await mockApi(page);
	let posted: Record<string, unknown> | null = null;
	await page.route(/\/api\/v1\/accounts\/\d+\/recurring-invoices(\?.*)?$/, (route) => {
		const request = route.request();
		if (request.method() === 'POST') {
			posted = request.postDataJSON();
			return route.fulfill({ status: 201, contentType: 'application/json', body: JSON.stringify({ ...RECURRING[0], id: 7, name: 'Sin fiscal', fiscal: false }) });
		}
		if (request.method() === 'GET') {
			const stored = posted ? [{ ...RECURRING[0], id: 7, name: 'Sin fiscal', fiscal: false }] : RECURRING;
			return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(stored) });
		}
		return route.fallback();
	});
	await page.goto('/clients');
	await page.getByTestId('client-recurring').first().click();
	const dialog = page.getByRole('dialog');
	await expect(dialog.getByTestId('recurring-non-fiscal-badge')).toHaveCount(0);

	await dialog.getByTestId('recurring-new').click();
	await expect(dialog.getByTestId('recurring-fiscal')).toHaveValue('fiscal');
	await dialog.getByLabel('Nombre de la plantilla').fill('Sin fiscal');
	await dialog.getByTestId('recurring-fiscal').selectOption('non-fiscal');
	await dialog.getByLabel('Descripción').first().fill('Servicio mensual');
	await dialog.getByLabel('Precio unit.').first().fill('100');
	await dialog.getByRole('button', { name: 'Guardar plantilla' }).click();
	await expect.poll(() => posted).toMatchObject({ fiscal: false, name: 'Sin fiscal' });
	await expect(dialog.getByTestId('recurring-non-fiscal-badge')).toBeVisible();
});
