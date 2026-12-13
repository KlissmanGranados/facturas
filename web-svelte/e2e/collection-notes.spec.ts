import { expect, test, type Page } from '@playwright/test';
import { mockApi } from './fixtures/session';

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

async function assertDeleteNoteRequiresExactNumber(page: Page, path: string, invoiceNumber: string): Promise<void> {
	let deleteRequests = 0;
	await page.route('**/api/v1/accounts/*/invoices/*', (route) => {
		if (route.request().method() === 'DELETE') deleteRequests++;
		return route.fallback();
	});
	await page.goto(path);
	await page.getByText(invoiceNumber, { exact: true }).first().click();
	await page.getByRole('button', { name: 'Eliminar nota' }).click();

	const dialog = page.getByRole('alertdialog');
	await expect(dialog).toContainText('Esta acción no se puede deshacer');
	const confirmButton = dialog.getByRole('button', { name: 'Eliminar nota' });
	await expect(confirmButton).toBeDisabled();
	const numberField = page.getByTestId('confirm-required-text');
	await numberField.fill(`${invoiceNumber}-wrong`);
	await expect(confirmButton).toBeDisabled();
	await expect.poll(() => deleteRequests).toBe(0);

	await numberField.fill(invoiceNumber);
	await expect(confirmButton).toBeEnabled();
	await confirmButton.click();
	await expect.poll(() => deleteRequests).toBe(1);
}

test('deleting a collection note requires entering its exact number', async ({ page }) => {
	await assertDeleteNoteRequiresExactNumber(page, '/invoices', 'F-000001');
});

test('deleting a payment note requires entering its exact number', async ({ page }) => {
	await assertDeleteNoteRequiresExactNumber(page, '/payables', '000001');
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
	await page.locator('input[data-line="0"]').fill('Servicio');
	await page.getByRole('button', { name: 'Guardar nota' }).locator('visible=true').first().click();

	await expect(page.getByText('NF-000007').first()).toBeVisible();
	expect(created).toMatchObject({ direction: 'issued', fiscal: false });
	expect(created).not.toHaveProperty('invoice_number');
});

test('a non-fiscal collection note carries the No fiscal badge in the list', async ({ page }) => {
	await page.goto('/invoices');
	await expect(page.getByTestId('invoice-non-fiscal-badge')).toHaveCount(1);
	await expect(page.getByText('NF-000001').first()).toBeVisible();
});

test('a payment note gets its number from the server and requires the supplier reference', async ({ page }) => {
	let created: Record<string, unknown> | null = null;
	await page.route('**/api/v1/accounts/*/invoices', (route) => {
		if (route.request().method() !== 'POST') return route.fallback();
		created = route.request().postDataJSON();
		return route.fulfill({
			status: 201,
			contentType: 'application/json',
			body: JSON.stringify({ id: 98, direction: 'received', invoice_number: '000005', supplier_reference: 'F-7781', date: '2026-11-27', client_id: 1, currency_code: 'VES', exchange_rate: 1, rate_currency_code: 'VES' })
		});
	});
	await page.goto('/editor?direction=received');

	const number = page.locator('#editor-number');
	await expect(number).toHaveValue('000005');
	await expect(number).toHaveJSProperty('readOnly', true);
	await expect(page.getByTestId('editor-number-hint')).toContainText('Se asignará al guardar');
	await expect(page.locator('#editor-fiscal')).toHaveCount(0);
	await expect(page.getByLabel('Referencia del proveedor')).toBeEditable();

	await page.locator('button[aria-haspopup="listbox"]').click();
	await page.getByRole('option').first().click();
	await page.locator('input[data-line="0"]').fill('Servicio');
	const save = page.getByRole('button', { name: 'Guardar nota' }).locator('visible=true').first();
	await save.click();
	expect(created).toBeNull();

	await page.getByLabel('Referencia del proveedor').fill('F-7781');
	await save.click();
	await expect(page.getByText('000005').first()).toBeVisible();
	expect(created).toMatchObject({ direction: 'received', supplier_reference: 'F-7781' });
	expect(created).not.toHaveProperty('invoice_number');
});

test('the sheet of a payment note shows PAGADO A and the supplier reference under the number', async ({ page }) => {
	await page.goto('/editor?direction=received');
	const sheet = page.locator('article.sheet');
	await expect(sheet.getByText('PAGADO A')).toHaveCount(1);
	await expect(sheet.getByText('PROVEEDOR', { exact: true })).toHaveCount(0);
	await expect(sheet.getByText('FACTURADO A')).toHaveCount(0);
	await page.getByLabel('Referencia del proveedor').fill('F-7781');
	await expect(page.getByTestId('sheet-supplier-ref')).toHaveText('REF. PROVEEDOR F-7781');
	await expect(sheet.getByText('N.º 000005')).toHaveCount(1);
	await expect(page.getByTestId('sheet-stamp')).toHaveCount(0);
	await expect(page.getByTestId('sheet-void')).toHaveCount(0);
});

test('payment notes list the supplier reference under their number', async ({ page }) => {
	await page.goto('/payables');
	await expect(page.getByTestId('invoice-supplier-ref').first()).toContainText('Ref. SUP-77');
	await expect(page.getByText('000001').first()).toBeVisible();
});

test('the sheet of a collection note shows COBRADO A and no status mark while pending', async ({ page }) => {
	await page.goto('/invoices');
	await page.getByText('F-000001', { exact: true }).first().click();
	const sheet = page.getByRole('dialog').locator('article.sheet');
	await expect(sheet.getByText('COBRADO A')).toBeVisible();
	await expect(sheet.getByText('FACTURAR A')).toHaveCount(0);
	await expect(page.getByTestId('sheet-stamp')).toHaveCount(0);
	await expect(page.getByTestId('sheet-void')).toHaveCount(0);
});

test('a paid collection note shows the COBRADA stamp with the bank date and reference, clear of the totals', async ({ page }) => {
	await page.goto('/invoices');
	await page.getByText('F-000002').first().click();
	const sheet = page.getByRole('dialog').locator('article.sheet');
	const stamp = sheet.getByTestId('sheet-stamp');
	await expect(stamp).toContainText('COBRADA');
	await expect(stamp).toContainText('Ref. 001234567890');
	await expect(sheet.getByTestId('sheet-void')).toHaveCount(0);
	const stampBox = (await stamp.boundingBox())!;
	const totalsBox = (await sheet.locator('.totals').boundingBox())!;
	const apart =
		stampBox.x + stampBox.width <= totalsBox.x + 2 ||
		stampBox.y + stampBox.height <= totalsBox.y + 2 ||
		totalsBox.y + totalsBox.height <= stampBox.y + 2;
	expect(apart).toBe(true);
	const transform = await stamp.evaluate((element) => getComputedStyle(element).transform);
	expect(transform).not.toBe('none');
});

test('a paid payment note reads PAGADA and a voided note carries the ANULADA watermark', async ({ page }) => {
	await page.goto('/payables');
	await page.getByText('000002').first().click();
	let sheet = page.getByRole('dialog').locator('article.sheet');
	await expect(sheet.getByTestId('sheet-stamp')).toContainText('PAGADA');
	await expect(sheet.getByTestId('sheet-stamp')).not.toContainText('Ref.');
	await page.keyboard.press('Escape');

	await page.getByText('000003').first().click();
	sheet = page.getByRole('dialog').locator('article.sheet');
	await expect(sheet.getByTestId('sheet-void')).toHaveText('ANULADA');
	await expect(sheet.getByTestId('sheet-stamp')).toHaveCount(0);
	await expect(sheet.getByText('PAGADO A')).toBeVisible();
});

test('a note can fix its amounts in a base currency: converted line price, totals and payload', async ({ page }) => {
	let created: Record<string, unknown> | null = null;
	await page.route('**/api/v1/accounts/*/invoices', (route) => {
		if (route.request().method() !== 'POST') return route.fallback();
		created = route.request().postDataJSON();
		return route.fulfill({
			status: 201,
			contentType: 'application/json',
			body: JSON.stringify({ id: 98, direction: 'issued', invoice_number: 'F-000009', date: '2026-11-27', client_id: 1, currency_code: 'VES', exchange_rate: 40, rate_currency_code: 'USD', amounts_in: 'base' })
		});
	});
	await page.goto('/editor');
	await expect(page.getByTestId('editor-amounts-in')).toBeVisible();

	await page.getByLabel('En una moneda base y convertir al generar').check();
	// The base currency starts different from the note's, so the same-currency error does not show up unprompted.
	await expect(page.locator('#editor-rate-currency')).toHaveValue('USD');
	await expect(page.getByTestId('editor-base-same')).toHaveCount(0);
	await page.locator('#editor-rate').fill('40');

	await page.locator('[data-line="0"]').fill('Servicio');
	await page.getByTestId('editor-base-price').first().fill('10');
	await expect(page.getByTestId('editor-converted-price').first()).toContainText('400');

	await page.locator('button[aria-haspopup="listbox"]').click();
	await page.getByRole('option').first().click();
	await page.locator('input[data-line="0"]').fill('Servicio');
	await page.getByRole('button', { name: 'Guardar nota' }).locator('visible=true').first().click();
	await expect(page.getByText('F-000009').first()).toBeVisible();
	expect(created).toMatchObject({ amounts_in: 'base', rate_currency_code: 'USD', exchange_rate: 40 });
	expect((created as unknown as { items: unknown[] }).items[0]).toEqual({ description: 'Servicio', quantity: 1, unit_price: 400, base_unit_price: 10 });
});
