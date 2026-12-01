import { expect, test, type Page } from '@playwright/test';
import { mockApi } from './fixtures/session';
import { INVOICES, SETTINGS } from './fixtures/data';

const phone = (page: Page) => (page.viewportSize()?.width ?? 0) < 640;

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

/** Notes calculated in a rate currency (USD) but issued in the account currency (Bs): the dashboard shows the secondary line. */
async function withUsdRate(page: Page) {
	const mixed = INVOICES.map((invoice) => ({ ...invoice, rate_currency_code: 'USD', rate_currency_symbol: '$', exchange_rate: 40 }));
	await page.route('**/api/v1/accounts/*/invoices?*', (route) => {
		const direction = new URL(route.request().url()).searchParams.get('direction') ?? 'issued';
		return route.fulfill({ json: mixed.filter((invoice) => invoice.direction === direction) });
	});
}

test.describe('S19 dashboard phone header', () => {
	test('does not leave the payment-note button alone on phones', async ({ page }) => {
		test.skip(!phone(page), 'phone header');
		await page.goto('/');
		await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
		await expect(page.getByRole('button', { name: 'Registrar nota de pago' })).toBeHidden();
		await expect(page.getByRole('button', { name: 'Crear nota de cobro' })).toBeHidden();
	});

	test('desktop keeps both header actions', async ({ page }) => {
		test.skip(phone(page), 'desktop header');
		await page.goto('/');
		await expect(page.getByRole('main').getByRole('button', { name: 'Registrar nota de pago' })).toBeVisible();
	});
});

test.describe('S20 note cards are tappable as a whole', () => {
	test('a tap on the body of a dashboard card opens the detail', async ({ page }) => {
		test.skip(!phone(page), 'phone cards');
		await page.goto('/');
		const card = page.locator('.recent ul.cards > li').first();
		await expect(card).toBeVisible();
		const subtitle = card.locator('.subtitle');
		await subtitle.click();
		await expect(page.getByRole('dialog')).toBeVisible();
	});

	test('a tap on the body of an /invoices card opens the detail (selection mode keeps the checkbox)', async ({ page }) => {
		test.skip(!phone(page), 'phone cards');
		await page.goto('/invoices');
		await page.locator('ul.cards > li').first().locator('.subtitle').click();
		await expect(page.getByRole('dialog')).toBeVisible();
		await page.keyboard.press('Escape');
		await page.getByTestId('selection-start').click();
		await page.locator('ul.cards > li').first().locator('.subtitle').click();
		await expect(page.getByRole('dialog')).toHaveCount(0);
		await expect(page.getByText('1 seleccionada').or(page.getByText(/seleccionad/)).first()).toBeVisible();
	});
});

test.describe('S21 dashboard details', () => {
	test('recent-note totals carry the secondary line like /invoices', async ({ page }) => {
		await withUsdRate(page);
		await page.route('**/api/v1/accounts/*/settings', (route) => route.fulfill({ json: { ...SETTINGS, currency_code: 'USD', currency_symbol: '$' } }));
		await page.goto('/');
		await expect(page.locator('.recent')).toContainText('≈');
	});

	test('direction is a visible label, not only a colour', async ({ page }) => {
		await page.goto('/');
		const recent = page.locator('.recent');
		await expect(recent.getByText('Cobro', { exact: true }).first()).toBeVisible();
		await page.locator('.filters').getByRole('button', { name: 'Pagos' }).click();
		await expect(recent.getByText('Pago', { exact: true }).first()).toBeVisible();
	});

	test('chart value labels are at least 12px', async ({ page }) => {
		await page.goto('/');
		const label = page.locator('.chart .value').first();
		await expect(label).toBeAttached();
		const size = await label.evaluate((node) => parseFloat(getComputedStyle(node).fontSize));
		expect(size).toBeGreaterThanOrEqual(12);
	});

	test('the amounts currency lives in the subtitle and the panels align to the top', async ({ page }) => {
		await page.goto('/');
		await expect(page.locator('.currency')).toHaveCount(0);
		await expect(page.locator('main header, main .page-header, main').first()).toContainText(/Montos en/);
		const first = page.getByRole('heading', { level: 1 });
		await expect(first).toBeVisible();
		const align = await page.locator('.panels').evaluate((node) => getComputedStyle(node).alignItems);
		expect(align).toBe('start');
	});

	test('desktop «Nueva» menu and the phone sheet offer the same options', async ({ page }) => {
		await page.goto('/');
		const host = (page.viewportSize()?.width ?? 0) < 900 ? page.locator('.bottom-nav-host') : page.locator('header.nav-desktop');
		await host.getByRole('button', { name: 'Nueva' }).click();
		await expect(page.getByRole('menuitem')).toHaveText(['Nota de cobro', 'Nota de pago', 'Cliente']);
	});
});

test.describe('S22 lists', () => {
	test('the filtered empty state offers «Limpiar filtros»', async ({ page }) => {
		// The mocked API does not filter: any search term answers an empty list.
		await page.route('**/api/v1/accounts/*/invoices?*', (route) => {
			const params = new URL(route.request().url()).searchParams;
			const filtered = [...params.keys()].some((key) => !['direction', 'limit', 'offset'].includes(key));
			return route.fulfill({ json: filtered ? [] : INVOICES.filter((invoice) => invoice.direction === (params.get('direction') ?? 'issued')) });
		});
		await page.goto('/invoices');
		const search = phone(page) ? page.getByPlaceholder('Buscar por N.º o RIF') : page.getByLabel('N.º de nota');
		await search.fill('zzz-nope');
		await search.press('Enter');
		await expect(page.getByText('Sin resultados')).toBeVisible();
		await page.locator('main').getByRole('button', { name: 'Limpiar filtros' }).last().click();
		await expect(page.getByText('Sin resultados')).toHaveCount(0);
		await expect(page.getByText('F-000001').first()).toBeVisible();
	});

	test('«Número» is sortable', async ({ page }) => {
		test.skip(phone(page), 'desktop table');
		await page.goto('/invoices');
		await page.getByTestId('sort-number').click();
		await expect(page.locator('th[aria-sort="ascending"]')).toContainText('Número');
		await page.getByTestId('sort-number').click();
		await expect(page.locator('tbody tr').first()).toContainText('NF-000001');
	});

	test('the row menu status items are radio menu items with a check icon', async ({ page }) => {
		test.skip((page.viewportSize()?.width ?? 0) < 640, 'popover menu');
		await page.goto('/invoices');
		const row = page.locator('tbody tr', { hasText: 'F-000001' }).first();
		await row.getByRole('button', { name: 'Más acciones' }).click();
		const items = page.getByRole('menuitemradio');
		await expect(items).toHaveCount(3);
		await expect(items.filter({ hasText: 'Pendiente' })).toHaveAttribute('aria-checked', 'true');
		await expect(items.filter({ hasText: 'Pendiente' }).locator('svg')).toHaveCount(1);
		await expect(items.filter({ hasText: 'Pagada' }).locator('svg')).toHaveCount(0);
		await expect(items.first()).not.toContainText(/[○●]/);
	});
});

test.describe('S23 detail table on phones', () => {
	test('large amounts do not clip IMPORTE', async ({ page }) => {
		test.skip(!phone(page), 'phone modal');
		const big = {
			...INVOICES[0],
			items: [{ id: 1, description: 'Servicio de consultoría', quantity: 1500.5, unit_price: 1234567.89 }, { id: 2, description: 'Licencia', quantity: 1, unit_price: 9999999.99 }]
		};
		await page.route('**/api/v1/accounts/*/invoices/1', (route) => route.fulfill({ json: big }));
		await page.goto('/invoices');
		await page.getByText('F-000001').first().click();
		const dialog = page.getByRole('dialog');
		await expect(dialog.getByRole('columnheader', { name: /IMPORTE/ })).toBeVisible();
		const sheet = (await dialog.locator('.sheet').boundingBox())!;
		const header = (await dialog.getByRole('columnheader', { name: /IMPORTE/ }).boundingBox())!;
		expect(header.x + header.width).toBeLessThanOrEqual(sheet.x + sheet.width + 0.5);
		const cell = (await dialog.locator('table.items tbody tr').first().locator('td').last().boundingBox())!;
		expect(cell.x + cell.width).toBeLessThanOrEqual(sheet.x + sheet.width + 0.5);
		expect(await dialog.locator('.items-scroll').evaluate((node) => node.scrollWidth <= node.clientWidth + 1)).toBe(true);
	});
});

test.describe('S24 detail header on phones', () => {
	test('attach-to-email labels are at least 44px tall and delete is apart from «Cambiar estado»', async ({ page }) => {
		test.skip(!phone(page), 'phone modal');
		await page.goto('/invoices');
		await page.getByText('F-000001').first().click();
		const dialog = page.getByRole('dialog');
		const label = dialog.locator('label.send-flag').first();
		await expect(label).toBeVisible();
		expect((await label.boundingBox())!.height).toBeGreaterThanOrEqual(44);
		const status = (await dialog.getByRole('button', { name: 'Cambiar estado' }).boundingBox())!;
		const del = (await dialog.getByRole('button', { name: 'Eliminar nota' }).boundingBox())!;
		const sameRow = del.y < status.y + status.height && status.y < del.y + del.height;
		const gap = sameRow ? del.x - (status.x + status.width) : del.y - (status.y + status.height);
		expect(gap).toBeGreaterThanOrEqual(16);
	});
});
