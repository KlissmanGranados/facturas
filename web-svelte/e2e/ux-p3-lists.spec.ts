import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';
import { INVOICES } from './fixtures/data';

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

test.describe('phone note cards', () => {
	test.beforeEach(async ({ page }, info) => {
		test.skip(info.project.name !== '1280', 'sets its own widths');
		await page.setViewportSize({ width: 360, height: 780 });
	});

	test('tapping the card body opens the detail and there is no separate "Ver" button', async ({ page }) => {
		await page.goto('/invoices');
		const first = page.locator('ul.cards > li').first();
		await expect(first).toBeVisible();
		await expect(first.getByRole('button', { name: 'Ver', exact: true })).toHaveCount(0);
		await first.locator('.subtitle').click();
		await expect(page.getByRole('dialog')).toBeVisible();
	});

	test('tapping "Más acciones" opens the menu only', async ({ page }) => {
		await page.goto('/invoices');
		const first = page.locator('ul.cards > li').first();
		await first.getByRole('button', { name: 'Más acciones' }).click();
		await expect(page.getByRole('menuitem', { name: /Editar/ })).toBeVisible();
		await page.keyboard.press('Escape');
		await expect(page.getByRole('dialog')).toHaveCount(0);
	});

	test('in selection mode a tap on the card toggles it instead of opening it', async ({ page }) => {
		await page.goto('/invoices');
		await page.getByTestId('selection-start').click();
		const first = page.locator('ul.cards > li').first();
		await first.locator('.subtitle').click();
		await expect(page.getByRole('region', { name: /1 seleccionada/ })).toBeVisible();
		await expect(page.getByRole('dialog')).toHaveCount(0);
		await first.locator('.subtitle').click();
		await expect(page.getByRole('region', { name: /1 seleccionada/ })).toHaveCount(0);
	});

	test('the total is 16px with the equivalence at 12px below it, right-aligned', async ({ page }) => {
		// The fixture notes are all in the account currency (no equivalence): serve one in USD with a VES rate.
		const usd = { ...INVOICES[0], currency_code: 'USD', currency_symbol: '$', rate_currency_code: 'VES', rate_currency_symbol: 'Bs.', exchange_rate: 0.025 };
		await page.route(/\/api\/v1\/accounts\/\d+\/invoices(\?.*)?$/, (route) => route.fulfill({ json: [usd] }));
		await page.goto('/invoices');
		const total = page.locator('ul.cards .total-main').first();
		await expect(total).toHaveCSS('font-size', '16px');
		await expect(page.locator('ul.cards .equivalent').first()).toHaveCSS('font-size', '12px');
		await expect(page.locator('ul.cards .amounts').first()).toHaveCSS('text-align', 'right');
	});
});

test('status badges carry an icon next to the text', async ({ page }) => {
	await page.goto('/invoices');
	const badges = page.locator('.badge.success, .badge.warning, .badge.danger').filter({ hasText: /Cobrada|Pendiente|Anulada|Pagada/ });
	await expect(badges.first()).toBeVisible();
	const count = await badges.count();
	for (let i = 0; i < count; i++) await expect(badges.nth(i).locator('svg')).toHaveCount(1);
});

test('at 1000px the "Más acciones" button is reachable without scrolling sideways', async ({ page }, info) => {
	test.skip(info.project.name !== '1280', 'sets its own widths');
	await page.setViewportSize({ width: 1000, height: 800 });
	for (const route of ['/invoices', '/clients']) {
		await page.goto(route);
		const button = page.locator('tbody tr').first().getByRole('button', { name: 'Más acciones' });
		await expect(button).toBeVisible();
		const box = await button.boundingBox();
		expect(box!.x).toBeGreaterThanOrEqual(0);
		expect(box!.x + box!.width).toBeLessThanOrEqual(1000);
	}
});

test('the calendar button sits inside the date input box', async ({ page }, info) => {
	test.skip(info.project.name !== '1280', 'sets its own widths');
	await page.setViewportSize({ width: 1280, height: 800 });
	await page.goto('/invoices');
	await page.waitForLoadState('networkidle');
	const input = page.locator('#filter-from');
	await expect(input).toBeVisible();
	const field = page.locator('.date-field-box', { has: input });
	const button = field.getByRole('button', { name: 'Abrir calendario' });
	const inputBox = (await input.boundingBox())!;
	const buttonBox = (await button.boundingBox())!;
	expect(buttonBox.x).toBeGreaterThanOrEqual(inputBox.x);
	expect(buttonBox.x + buttonBox.width).toBeLessThanOrEqual(inputBox.x + inputBox.width + 0.5);
	expect(buttonBox.y).toBeGreaterThanOrEqual(inputBox.y - 0.5);
	expect(buttonBox.y + buttonBox.height).toBeLessThanOrEqual(inputBox.y + inputBox.height + 0.5);
});

test('a pending export shows a progress indicator inside a polite live region', async ({ page }, info) => {
	test.skip(info.project.name !== '1280', 'sets its own widths');
	await page.setViewportSize({ width: 1280, height: 800 });
	await page.route('**/api/v1/accounts/*/exports', (route) =>
		route.fulfill({
			status: 200,
			contentType: 'application/json',
			body: JSON.stringify([
				{ id: 7, direction: 'issued', status: 'processing', file_name: 'facturas-en-proceso.zip', invoice_count: 3, size_bytes: null, created_at: '2026-04-01T10:00:00Z', finished_at: null, expires_at: null, error_code: null }
			])
		})
	);
	await page.goto('/exports');
	const state = page.getByTestId('export-state').first();
	await expect(state).toHaveAttribute('aria-live', 'polite');
	await expect(state.locator('progress')).toBeVisible();
});
