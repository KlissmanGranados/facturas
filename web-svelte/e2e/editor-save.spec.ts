import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';
import { INVOICES } from './fixtures/data';

test('pressing Save and Ctrl+S again while the first save is in flight creates one invoice and locks the form', async ({ page }) => {
	await mockApi(page);
	let created = 0;
	let release!: () => void;
	const gate = new Promise<void>((done) => (release = done));
	await page.route('**/api/v1/accounts/*/invoices', async (route) => {
		if (route.request().method() !== 'POST') return route.fallback();
		created++;
		await gate;
		return route.fulfill({ status: 201, contentType: 'application/json', body: JSON.stringify({ ...INVOICES[0], id: 99 }) });
	});
	await page.goto('/editor');
	await page.locator('button[aria-haspopup="listbox"]').click();
	await page.getByRole('option').first().click();
	await page.locator('input[data-line="0"]').fill('Servicio');

	const save = page.getByRole('button', { name: 'Guardar nota' }).locator('visible=true').first();
	await save.click();
	await expect.poll(() => created).toBe(1);
	await expect(save).toBeDisabled();
	await expect(page.locator('input[data-line="0"]')).toBeDisabled();
	await page.keyboard.press('Control+s');
	release();
	await expect(page).toHaveURL(/\/invoices/);
	expect(created).toBe(1);
});
