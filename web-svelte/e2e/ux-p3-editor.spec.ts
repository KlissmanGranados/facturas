import { expect, test, type Page } from '@playwright/test';
import { mockApi } from './fixtures/session';

const width = (page: Page) => page.viewportSize()?.width ?? 0;
const phone = (page: Page) => width(page) < 640;
const SECTIONS = ['Impuestos', 'Retenciones', 'Notas', 'Adjuntos'];

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

test('a new note starts with Impuestos folded and shows its summary; tapping unfolds it', async ({ page }) => {
	test.skip(!phone(page), 'phones only');
	await page.goto('/editor');
	const toggle = page.getByRole('button', { name: 'Impuestos', exact: true });
	await expect(toggle).toHaveAttribute('aria-expanded', 'false');
	await expect(page.getByTestId('editor-taxes-summary')).toContainText('IVA General');
	await expect(page.getByTestId('editor-taxes-summary')).toContainText('aplicado');
	await expect(page.getByRole('checkbox', { name: /IVA General/ })).toBeHidden();
	await toggle.click();
	await expect(toggle).toHaveAttribute('aria-expanded', 'true');
	await expect(page.getByRole('checkbox', { name: /IVA General/ }).first()).toBeVisible();
	await expect(page.getByTestId('editor-taxes-summary')).toHaveCount(0);
});

test('Notas and Adjuntos start folded with their summaries', async ({ page }) => {
	test.skip(!phone(page), 'phones only');
	await page.goto('/editor');
	await expect(page.getByTestId('editor-notes-section-summary')).toHaveText('Sin notas');
	await expect(page.getByTestId('editor-attachments-summary')).toContainText('Sin adjuntos');
	await expect(page.getByRole('button', { name: 'Notas', exact: true })).toHaveAttribute('aria-expanded', 'false');
	await expect(page.getByRole('button', { name: 'Adjuntos', exact: true })).toHaveAttribute('aria-expanded', 'false');
});

test('a refused save unfolds Retenciones when it holds the blocking alert', async ({ page }) => {
	test.skip(!phone(page), 'phones only');
	await page.route('**/api/v1/accounts/*/withholdings*', (route) =>
		route.fulfill({
			contentType: 'application/json',
			body: JSON.stringify([
				{ id: 7, name: 'Retención en euros', rate: 75, base: 'taxes', subtrahend: 10, subtrahend_currency_code: 'EUR', subtrahend_currency_symbol: '€', is_default: false, active: true }
			])
		})
	);
	await page.goto('/editor');
	const toggle = page.getByRole('button', { name: 'Retenciones', exact: true });
	await toggle.click();
	await page.getByRole('checkbox', { name: /Retención en euros/ }).check();
	await toggle.click();
	await expect(toggle).toHaveAttribute('aria-expanded', 'false');
	await page.keyboard.press('Control+s');
	await expect(toggle).toHaveAttribute('aria-expanded', 'true');
	await expect(page.getByRole('alert').filter({ hasText: 'sustraendo' })).toBeVisible();
});

test('desktop shows no toggle and every section is open', async ({ page }) => {
	test.skip(width(page) < 1280, 'desktop only');
	await page.goto('/editor');
	for (const name of SECTIONS) {
		await expect(page.getByRole('heading', { name, exact: true })).toBeVisible();
		await expect(page.getByRole('button', { name, exact: true })).toHaveCount(0);
	}
	await expect(page.locator('button.toggle')).toHaveCount(0);
	await expect(page.getByRole('checkbox', { name: /IVA General/ }).first()).toBeVisible();
	await expect(page.locator('#editor-notes')).toBeVisible();
});

test('desktop keeps the rate input at most 200 px wide', async ({ page }) => {
	test.skip(width(page) < 1280, 'desktop only');
	await page.goto('/editor');
	await expect(page.getByTestId('editor-amounts-in')).toBeVisible();
	await page.getByLabel('En una moneda base y convertir al generar').check();
	await page.locator('#editor-rate-currency').selectOption('USD');
	const box = await page.locator('#editor-rate').boundingBox();
	expect(box!.width).toBeLessThanOrEqual(200);
	await expect(page.locator('#editor-rate')).toHaveCSS('text-align', 'right');
});
