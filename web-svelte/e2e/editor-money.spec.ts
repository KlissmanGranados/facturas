import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

// 1 VES = 40 USD in the mock: 100 / 40 = 2.50 and 2.50 x 40 = 100.00 exactly, so the example has no cent of rounding.
const RATE = 40;

test('switching a USD note to base amounts keeps its total: the base prices are seeded at the new rate (S36)', async ({ page }) => {
	await mockApi(page);
	await page.route('**/exchange-rates/suggestion*', (route) =>
		route.fulfill({
			json: { available: true, rate: RATE, source: 'BCV', source_url: 'https://example.com', fetched_at: '2026-11-26T12:00:00Z', age_seconds: 60, stale: false }
		})
	);
	await page.goto('/editor');
	await expect(page.getByTestId('editor-amounts-in')).toBeVisible();

	// A USD note with one line of 100, both currencies still the same.
	await page.locator('#editor-currency').selectOption('USD');
	await page.locator('#editor-rate-currency').selectOption('USD');
	await page.locator('[data-line="0"]').fill('Servicio');
	const price = page.getByLabel('Precio unit.').first();
	await price.fill('100');
	await price.blur();
	await expect(page.getByTestId('editor-line-amount').first()).toContainText('100,00');

	await page.getByLabel('En una moneda base y convertir al generar').check();
	// The default base currency (VES) brings its rate; the line keeps its worth instead of becoming 100 x rate.
	await expect(page.locator('#editor-rate-currency')).toHaveValue('VES');
	await expect(page.locator('#editor-rate')).toHaveValue('40');
	await expect(page.getByTestId('editor-base-price').first()).toHaveValue('2,5');
	await expect(page.getByTestId('editor-line-approx').first()).toContainText('100,00');
	await expect(page.getByTestId('editor-line-approx').first()).not.toContainText('4.000');
});

const UT_WITHHOLDING = { id: 9, name: 'ISLR U.T.', rate: 10, base: 'subtotal', subtrahend_kind: 'tax_unit_factor', subtrahend_factor: 10, subtrahend: null, is_default: false, active: true };

test('a failed tax-unit lookup is shown, blocks saving and a retry clears it (S37)', async ({ page }) => {
	await mockApi(page);
	let lookups = 0;
	let created = 0;
	await page.route('**/api/v1/accounts/*/withholdings', (route) => route.fulfill({ json: [UT_WITHHOLDING] }));
	await page.route('**/api/v1/tax-units/on/*', (route) => {
		lookups++;
		if (lookups === 1) return route.fulfill({ status: 500, json: { error: { code: 'internal' } } });
		return route.fulfill({ json: { id: 1, valid_from: '2026-01-01', value: 43, source: 'manual', created_at: '2026-01-01T00:00:00Z' } });
	});
	await page.route('**/api/v1/accounts/*/invoices', (route) => {
		if (route.request().method() !== 'POST') return route.fallback();
		created++;
		return route.fulfill({ status: 201, json: { id: 99, direction: 'issued', invoice_number: 'F-000099', date: '2026-11-27', client_id: 1, currency_code: 'VES', exchange_rate: 1 } });
	});
	await page.goto('/editor');
	await page.locator('button[aria-haspopup="listbox"]').click();
	await page.getByRole('option').first().click();
	await page.locator('[data-line="0"]').fill('Servicio');
	const price = page.getByLabel('Precio unit.').first();
	await price.fill('1000');
	await price.blur();
	// On phones the withholdings section starts folded.
	if (!(await page.getByRole('checkbox', { name: /ISLR U\.T\./ }).isVisible())) await page.getByRole('button', { name: 'Retenciones', exact: true }).click();
	await page.getByRole('checkbox', { name: /ISLR U\.T\./ }).check();

	await expect(page.getByTestId('tax-unit-failed')).toBeVisible();
	await expect(page.getByRole('checkbox', { name: /ISLR U\.T\./ }).locator('..')).toContainText('sin confirmar');
	await page.getByRole('button', { name: 'Guardar nota' }).locator('visible=true').first().click();
	await expect(page.getByText('no es definitivo')).toBeVisible();
	expect(created).toBe(0);

	await page.getByTestId('tax-unit-retry').click();
	await expect(page.getByTestId('tax-unit-failed')).toHaveCount(0);
	await expect(page.getByRole('checkbox', { name: /ISLR U\.T\./ }).locator('..')).not.toContainText('sin confirmar');
});

test('an exchange rate of zero is refused before any request, with the message on the field (S38)', async ({ page }) => {
	await mockApi(page);
	let created = 0;
	await page.route('**/api/v1/accounts/*/invoices', (route) => {
		if (route.request().method() === 'POST') created++;
		return route.fallback();
	});
	await page.goto('/editor');
	await page.locator('#editor-currency').selectOption('USD');
	await page.locator('#editor-rate-currency').selectOption('VES');
	await page.locator('#editor-rate').fill('0');
	await page.locator('#editor-rate').blur();
	await page.locator('button[aria-haspopup="listbox"]').click();
	await page.getByRole('option').first().click();
	await page.locator('[data-line="0"]').fill('Servicio');
	await page.getByRole('button', { name: 'Guardar nota' }).locator('visible=true').first().click();
	await expect(page.getByTestId('editor-rate-error')).toHaveText('La tasa de cambio debe ser mayor que cero.');
	expect(created).toBe(0);
	await page.locator('#editor-rate').fill('36,5');
	await expect(page.getByTestId('editor-rate-error')).toHaveCount(0);
});
