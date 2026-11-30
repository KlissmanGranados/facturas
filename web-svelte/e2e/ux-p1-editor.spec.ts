import { expect, test, type Page } from '@playwright/test';
import { mockApi } from './fixtures/session';

const RATE = 1077.75;

/** On phones the Impuestos/Retenciones cards start folded: unfold the one titled `name`. */
async function unfold(page: Page, name: string) {
	// The editor renders after its data loads: wait for the title, then fold state decides (desktop has no toggle).
	await expect(page.getByRole('heading', { name, exact: true })).toBeVisible();
	const toggle = page.getByRole('button', { name, exact: true });
	if ((await toggle.count()) > 0 && (await toggle.getAttribute('aria-expanded')) === 'false') await toggle.click();
}

async function openBaseNote(page: Page) {
	await mockApi(page);
	await page.route('**/exchange-rates/suggestion*', (route) =>
		route.fulfill({
			json: { available: true, rate: RATE, source: 'Binance P2P', source_url: 'https://example.com', fetched_at: '2026-11-26T12:00:00Z', age_seconds: 60, stale: false }
		})
	);
	await page.goto('/editor');
	await expect(page.getByTestId('editor-amounts-in')).toBeVisible();
	await page.getByLabel('En una moneda base y convertir al generar').check();
	await page.locator('#editor-rate-currency').selectOption('USD');
}

test('the rate input shows the Spanish format when idle and accepts a comma or a dot', async ({ page }) => {
	await openBaseNote(page);
	const rate = page.locator('#editor-rate');
	await expect(rate).toHaveValue('1.077,75');
	await expect(rate).toHaveAttribute('type', 'text');
	await rate.fill('1234,5');
	await rate.blur();
	await expect(rate).toHaveValue('1.234,5');
	await rate.fill('40.25');
	await rate.blur();
	await expect(rate).toHaveValue('40,25');
	await rate.focus();
	await expect(rate).toHaveValue('40,25');
});

test('the preview keeps a space before the rate source and the source on its own element', async ({ page }) => {
	await openBaseNote(page);
	const rate = page.locator('article.sheet [data-testid="sheet-rate"]').first();
	await expect(rate).toBeAttached();
	const text = ((await rate.textContent()) ?? '').trim();
	expect(text).toMatch(/VES\s+\(Binance P2P\)/);
	await expect(rate.locator('.rate-source')).toHaveText('(Binance P2P)');
});

test('a withholding on a tax the note lacks never shows an empty tax name and cannot be ticked', async ({ page }) => {
	await mockApi(page);
	await page.route('**/api/v1/accounts/*/withholdings*', (route) =>
		route.fulfill({
			json: [{ id: 9, name: 'Retención sobre IVA', rate: 100, base: 'tax', base_tax_id: 1, subtrahend: null, is_default: false, active: true }]
		})
	);
	await page.goto('/editor');
	await unfold(page, 'Impuestos');
	await unfold(page, 'Retenciones');
	const card = page.locator('section.card', { has: page.getByRole('heading', { name: 'Retenciones' }) });
	await expect(card).toBeVisible();
	await page.getByRole('checkbox', { name: /IVA General/ }).first().uncheck();
	const box = card.getByRole('checkbox').first();
	await expect(box).toBeDisabled();
	const label = (await card.locator('label.checkbox').first().textContent()) ?? '';
	expect(label).not.toContain('de )');
	expect(label).toContain('IVA General');
	await expect(card.getByTestId('withholding-needs-tax')).toHaveText('Aplica IVA General para usar esta retención');
	await page.getByRole('checkbox', { name: /IVA General/ }).first().check();
	await expect(box).toBeEnabled();
});

test('tabbing into the rate input selects its text so typing replaces it', async ({ page }) => {
	await openBaseNote(page);
	const rate = page.locator('#editor-rate');
	await page.locator('#editor-rate-currency').focus();
	await page.keyboard.press('Tab');
	await expect(rate).toBeFocused();
	await page.keyboard.type('40');
	await expect(rate).toHaveValue('40');
	await rate.blur();
	await expect(rate).toHaveValue('40');
});
