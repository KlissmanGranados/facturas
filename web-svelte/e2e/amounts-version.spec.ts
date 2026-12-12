import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

/**
 * Two notes with the same line (2,90) and the same tax (5 %): 2,90 x 5 / 100 is an exact half cent, which the rounding of
 * version 1 takes down (0,14) and the rounding of version 2 takes up (0,15). Each note shows the figures of its own version.
 */
const note = (id: number, number: string, amountsVersion?: number) => ({
	id,
	direction: 'issued',
	invoice_number: number,
	fiscal: true,
	date: '2026-02-10',
	client_id: 1,
	notes: '',
	currency_code: 'USD',
	currency_symbol: '$',
	exchange_rate: 1,
	rate_currency_code: 'USD',
	rate_currency_symbol: '$',
	...(amountsVersion === undefined ? {} : { amounts_version: amountsVersion }),
	items: [{ id: id * 10, description: 'Servicio', quantity: 1, unit_price: 2.9 }],
	taxes: [{ id: id * 10, tax_id: 1, key: 't1', name: 'IVA', rate: 5 }],
	withholdings: [],
	status: 'PENDIENTE',
	email_sender_id: null,
	email_template_id: null
});

const NOTES = [note(101, 'F-000101', 1), note(102, 'F-000102', 2)];

test.beforeEach(async ({ page }) => {
	await mockApi(page, { invoices: NOTES });
});

test('the list shows each note total with the rounding of its own version', async ({ page }) => {
	await page.goto('/invoices');
	const first = page.locator('tr, ul.cards > li').filter({ hasText: 'F-000101' }).first();
	const second = page.locator('tr, ul.cards > li').filter({ hasText: 'F-000102' }).first();
	await expect(first).toContainText('$3,04');
	await expect(second).toContainText('$3,05');
});

test('the detail shows a tax of 0,14 for the version 1 note and 0,15 for the version 2 note', async ({ page }) => {
	await page.goto('/invoices');
	await page.getByText('F-000101').first().click();
	const dialog = page.getByRole('dialog');
	await expect(dialog).toContainText('IVA (5 %)');
	await expect(dialog).toContainText('$0,14');
	await expect(dialog).not.toContainText('$0,15');
	await expect(dialog).toContainText('$3,04');
	await page.keyboard.press('Escape');
	await expect(dialog).toBeHidden();

	await page.getByText('F-000102').first().click();
	await expect(dialog).toContainText('IVA (5 %)');
	await expect(dialog).toContainText('$0,15');
	await expect(dialog).not.toContainText('$0,14');
	await expect(dialog).toContainText('$3,05');
});
