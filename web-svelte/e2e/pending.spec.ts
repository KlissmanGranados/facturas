import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test('the PDF download is disabled while its request is held, and a second tap makes no second request', async ({ page, viewport }) => {
	test.skip((viewport?.width ?? 0) >= 640, 'phone viewports only');
	await mockApi(page);
	let posts = 0;
	let release!: () => void;
	const held = new Promise<void>((done) => (release = done));
	// Registered after the shared mock, so it answers first.
	await page.route('**/api/v1/accounts/*/invoices/export', async (route) => {
		if (route.request().method() !== 'POST') return route.fallback();
		posts++;
		await held;
		return route.fulfill({ status: 202, contentType: 'application/json', body: JSON.stringify({ id: 9, status: 'processing', file_name: 'f.pdf' }) });
	});
	await page.goto('/invoices');
	await page.getByText('F-000001', { exact: true }).first().click();
	const dialog = page.getByRole('dialog');
	const download = dialog.getByRole('button', { name: 'Descargar' });
	const before = await download.boundingBox();

	await download.click();
	await expect(download).toBeDisabled();
	await expect(download).toHaveAttribute('aria-busy', 'true');
	// The pending look neither moves the layout nor shrinks the touch target.
	const during = await download.boundingBox();
	expect(during?.width).toBe(before?.width);
	expect(during?.height).toBeGreaterThanOrEqual(34);
	// A second tap lands on a disabled button.
	await download.click({ force: true });
	expect(posts).toBe(1);

	release();
	await expect(download).toBeEnabled();
	expect(posts).toBe(1);
});

test('the attachment flag is disabled while its request is held, and is released when it settles', async ({ page, viewport }) => {
	test.skip((viewport?.width ?? 0) >= 640, 'phone viewports only');
	await mockApi(page);
	let puts = 0;
	let release!: () => void;
	const held = new Promise<void>((done) => (release = done));
	await page.route('**/api/v1/**/send-by-email', async (route) => {
		puts++;
		await held;
		return route.fallback();
	});
	await page.goto('/invoices');
	await page.getByText('F-000001', { exact: true }).first().click();
	const flag = page.getByRole('dialog').getByTestId('attachment-send-by-email');

	await flag.check();
	await expect(flag).toBeDisabled();
	expect(puts).toBe(1);

	release();
	await expect(flag).toBeEnabled();
	await expect(flag).toBeChecked();
	expect(puts).toBe(1);
});
