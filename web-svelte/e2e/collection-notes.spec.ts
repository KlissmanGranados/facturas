import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

test('a collection note gets its number from the server: read-only, per-sequence preview, server number after saving', async ({ page }) => {
	let created: Record<string, unknown> | null = null;
	await page.route('**/api/v1/accounts/*/invoices', (route) => {
		if (route.request().method() !== 'POST') return route.fallback();
		created = route.request().postDataJSON();
		return route.fulfill({
			status: 201,
			contentType: 'application/json',
			body: JSON.stringify({ id: 99, direction: 'issued', fiscal: false, invoice_number: 'NF-000007', date: '2026-11-27', client_id: 1, currency_code: 'VES', exchange_rate: 1, rate_currency_code: 'VES' })
		});
	});
	await page.goto('/editor');

	const number = page.locator('#editor-number');
	await expect(number).toHaveValue('F-000009');
	await expect(number).toHaveJSProperty('readOnly', true);
	await expect(page.getByTestId('editor-number-hint')).toContainText('Se asignará al guardar');
	await expect(page.getByTestId('sheet-non-fiscal')).toHaveCount(0);

	await page.locator('#editor-fiscal').selectOption({ label: 'No fiscal' });
	await expect(number).toHaveValue('NF-000002');
	await expect(page.getByTestId('sheet-non-fiscal')).toHaveText('NO FISCAL');

	await page.locator('button[aria-haspopup="listbox"]').click();
	await page.getByRole('option').first().click();
	await page.getByRole('button', { name: 'Guardar factura' }).locator('visible=true').first().click();

	await expect(page.getByText('NF-000007').first()).toBeVisible();
	expect(created).toMatchObject({ direction: 'issued', fiscal: false });
	expect(created).not.toHaveProperty('invoice_number');
});

test('a non-fiscal collection note carries the No fiscal badge in the list; payment notes keep their number field editable', async ({ page }) => {
	await page.goto('/invoices');
	await expect(page.getByTestId('invoice-non-fiscal-badge')).toHaveCount(1);
	await expect(page.getByText('NF-000001').first()).toBeVisible();

	await page.goto('/editor?direction=received');
	const number = page.locator('#editor-number');
	await expect(number).toHaveJSProperty('readOnly', false);
	await number.fill('SUP-123');
	await expect(number).toHaveValue('SUP-123');
	await expect(page.locator('#editor-fiscal')).toHaveCount(0);
});
