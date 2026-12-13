import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test('invoice detail modal is full-screen on phones with its actions in view', async ({ page, viewport }) => {
	test.skip((viewport?.width ?? 0) >= 640, 'full-screen modal is a <640px feature');
	await mockApi(page);
	await page.goto('/invoices');
	await page.getByText('F-000001', { exact: true }).first().click();

	const dialog = page.getByRole('dialog');
	await expect(dialog).toBeVisible();
	const box = await dialog.boundingBox();
	expect(box?.width).toBeGreaterThanOrEqual(viewport!.width - 1);
	expect(box?.height).toBeGreaterThanOrEqual(viewport!.height - 1);

	// The action row is on the first screen of the modal: no scrolling, neither the page nor the dialog.
	await expect(dialog.getByRole('button', { name: 'Descargar' })).toBeInViewport();
	expect(await dialog.evaluate((node) => node.scrollTop)).toBe(0);
	expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
});

test('detail shows the unsent badge and lets the owner flag an attachment for the email', async ({ page }) => {
	await mockApi(page);
	await page.goto('/invoices');
	await expect(page.getByTestId('invoice-unsent-badge').first()).toBeVisible();
	await page.getByText('F-000001', { exact: true }).first().click();

	const dialog = page.getByRole('dialog');
	const flag = dialog.getByTestId('attachment-send-by-email');
	await expect(flag).not.toBeChecked();
	await flag.check();
	await expect(flag).toBeChecked();
});
