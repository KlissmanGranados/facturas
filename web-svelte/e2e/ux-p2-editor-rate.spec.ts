import { expect, test, type Page } from '@playwright/test';
import { mockApi } from './fixtures/session';

const RATE = 1077.75;

async function openBaseNote(page: Page, base = 'USDT') {
	await mockApi(page);
	await page.route('**/exchange-rates/suggestion*', (route) =>
		route.fulfill({
			json: { available: true, rate: RATE, source: 'Binance P2P', source_url: 'https://example.com', fetched_at: '2026-11-26T12:00:00Z', age_seconds: 240, stale: false }
		})
	);
	await page.goto('/editor');
	await expect(page.getByTestId('editor-amounts-in')).toBeVisible();
	await page.getByLabel('En una moneda base y convertir al generar').check();
	await page.locator('#editor-rate-currency').selectOption(base);
}

test('the rate block shows one source line and the disclaimer only behind the info toggle', async ({ page }) => {
	await openBaseNote(page);
	await expect(page.getByTestId('editor-rate-source')).toHaveText(/Binance P2P · Actualizado hace 4 min/);
	await expect(page.getByTestId('editor-rate-info')).toHaveCount(0);
	const toggle = page.getByTestId('editor-rate-info-toggle');
	await expect(toggle).toHaveAttribute('aria-expanded', 'false');
	await toggle.click();
	await expect(toggle).toHaveAttribute('aria-expanded', 'true');
	await expect(page.getByTestId('editor-rate-info')).toContainText('Tasa sugerida y referencial');
	await expect(page.getByTestId('editor-rate-refresh')).toBeEnabled();
});

test('editing the rate offers "Usar sugerida" and clicking it restores the suggestion', async ({ page }) => {
	await openBaseNote(page);
	const rate = page.locator('#editor-rate');
	await expect(rate).toHaveValue('1.077,75');
	await expect(page.getByTestId('editor-rate-use-suggested')).toHaveCount(0);
	await rate.fill('1000');
	await rate.blur();
	const chip = page.getByTestId('editor-rate-use-suggested');
	await expect(chip).toHaveText('Usar sugerida (1.077,75)');
	await expect(page.getByTestId('editor-rate-source')).toBeVisible();
	await chip.click();
	await expect(rate).toHaveValue('1.077,75');
	await expect(chip).toHaveCount(0);
});

test('the amounts-in choice is a segmented radio group and the base option does not repeat the symbol', async ({ page }) => {
	await openBaseNote(page);
	const base = page.getByLabel('En una moneda base y convertir al generar');
	const invoice = page.getByLabel('En la moneda de la nota');
	await expect(base).toBeChecked();
	await invoice.check();
	await expect(invoice).toBeChecked();
	await expect(base).not.toBeChecked();
	await base.check();
	await expect(page.getByRole('group', { name: 'Conversión' })).toBeVisible();
	const label = await page.locator('#editor-rate-currency option[value="USDT"]').textContent();
	expect(label?.trim()).toBe('USDT — Tether (USDT)');
	await expect(page.getByTestId('editor-rate-example')).toHaveText('Ejemplo: 100 USDT → Bs. 107.775,00');
});

test('the totals and the preview both read "Fijado en USDT" in base mode', async ({ page }) => {
	await openBaseNote(page);
	await expect(page.getByTestId('totals-reference').first()).toContainText('Fijado en USDT');
	await expect(page.getByTestId('totals-reference').first()).not.toContainText('≈');
	const sheet = page.locator('article.sheet').first();
	await expect(sheet.getByTestId('sheet-reference')).toContainText('Fijado en USDT');
	await expect(sheet.getByTestId('sheet-reference')).not.toContainText('≈');
});
