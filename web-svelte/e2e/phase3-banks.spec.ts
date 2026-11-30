import { expect, test, type Page } from '@playwright/test';
import { mockApi } from './fixtures/session';
import * as data from './fixtures/data';

const desktop = (page: Page) => (page.viewportSize()?.width ?? 0) >= 900;

/** Serves 130 movements in pages, so the load-more control and the scroll exist. */
async function manyMovements(page: Page) {
	await page.route('**/api/v1/accounts/*/bank-movements*', async (route) => {
		const params = new URL(route.request().url()).searchParams;
		const offset = Number(params.get('offset') ?? 0);
		const limit = Number(params.get('limit') ?? 100);
		const all = Array.from({ length: 130 }, (_, index) => ({ ...data.MOVEMENTS[index % data.MOVEMENTS.length], id: index + 1 }));
		await route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(all.slice(offset, offset + limit)) });
	});
}

test.describe('banks desktop polish', () => {
	test.beforeEach(async ({ page }) => {
		test.skip(!desktop(page), 'desktop layout only');
		await mockApi(page);
		await manyMovements(page);
		await page.goto('/banks');
		await expect(page.getByText('Banesco operaciones principales').first()).toBeVisible();
	});

	test('delete lives in the row menu and stays disabled with the reason when there are movements', async ({ page }) => {
		const row = page.locator('.accounts-card tr').filter({ hasText: 'Mercantil USD' });
		await expect(row.getByRole('button', { name: 'Eliminar' })).toHaveCount(0);
		await row.getByRole('button', { name: 'Más acciones' }).click();
		await expect(page.getByRole('menuitem', { name: 'Eliminar' })).toBeEnabled();
		await page.keyboard.press('Escape');
		await page.locator('.accounts-card tr').filter({ hasText: 'Banesco operaciones principales' }).getByRole('button', { name: 'Más acciones' }).click();
		const locked = page.getByRole('menuitem', { name: 'Eliminar' });
		await expect(locked).toBeDisabled();
		await expect(locked).toHaveAttribute('title', 'No se puede eliminar: tiene 6 movimientos');
	});

	test('the selected account row has a distinct state', async ({ page }) => {
		const row = page.locator('.accounts-card tr').filter({ hasText: 'Mercantil USD' });
		const other = page.locator('.accounts-card tr').filter({ hasText: 'Banesco operaciones principales' });
		await row.getByText('Mercantil USD').click();
		await expect(row.locator('[aria-current="true"]')).toHaveCount(1);
		await expect(other.locator('[aria-current="true"]')).toHaveCount(0);
		const bg = (locator: typeof row) => locator.evaluate((element) => getComputedStyle(element).backgroundColor);
		expect(await bg(row)).not.toBe(await bg(other));
	});

	test('the movements header stays visible while scrolling and load more shows the count', async ({ page }) => {
		await page.getByRole('tab', { name: 'Movimientos' }).click();
		const header = page.locator('.movements-card thead th').first();
		await header.scrollIntoViewIfNeeded();
		await page.mouse.wheel(0, 900);
		await page.waitForTimeout(150);
		const box = await header.boundingBox();
		expect(box).not.toBeNull();
		expect(box!.y).toBeGreaterThanOrEqual(0);
		expect(box!.y).toBeLessThan(200);
		await expect(page.getByRole('button', { name: /Cargar más \(mostrando 100\)/ })).toBeVisible();
	});

	test('the filter actions sit on one row', async ({ page }) => {
		await page.getByRole('tab', { name: 'Movimientos' }).click();
		const apply = page.getByRole('button', { name: 'Buscar' });
		const clear = page.getByRole('button', { name: 'Limpiar' });
		const exportAll = page.getByRole('button', { name: 'Exportar todos' });
		const tops = await Promise.all([apply, clear, exportAll].map(async (button) => (await button.boundingBox())!.y));
		expect(Math.max(...tops) - Math.min(...tops)).toBeLessThan(4);
	});
});

test('the exports empty state offers a button to the invoices', async ({ page }) => {
	await mockApi(page);
	await page.route('**/api/v1/accounts/*/exports', (route) => route.fulfill({ status: 200, contentType: 'application/json', body: '[]' }));
	await page.goto('/exports');
	const go = page.getByRole('button', { name: 'Ir a Notas' });
	await expect(go).toBeVisible();
	await go.click();
	await expect(page).toHaveURL(/\/invoices$/);
});

test('every non-zero dashboard bar has a minimum height and a value label', async ({ page }) => {
	await mockApi(page);
	await page.goto('/');
	const bars = page.locator('[data-testid="chart-bar"]');
	await expect(bars.first()).toBeVisible();
	const count = await bars.count();
	let nonZero = 0;
	for (let index = 0; index < count; index++) {
		const bar = bars.nth(index);
		if ((await bar.getAttribute('data-zero')) === 'true') continue;
		nonZero++;
		expect((await bar.boundingBox())!.height).toBeGreaterThanOrEqual(6);
		await expect(bar).toHaveAttribute('aria-label', /\S/);
		await expect(bar.locator('.value')).toBeVisible();
	}
	expect(nonZero).toBeGreaterThan(0);
});

test('no movement table content is clipped at any width where the table renders', async ({ page }) => {
	test.skip((page.viewportSize()?.width ?? 0) < 768, 'phones render cards, not the table');
	await mockApi(page);
	await page.goto('/banks');
	await expect(page.getByText('Banesco operaciones principales').first()).toBeVisible();
	const tab = page.getByRole('tab', { name: 'Movimientos' });
	if (await tab.isVisible()) await tab.click();
	const table = page.locator('.movements-card table');
	await expect(table).toBeVisible();
	const { scroll, client, overflowX } = await page.locator('.movements-card .table-wrap').evaluate((wrap) => ({
		scroll: wrap.querySelector('table')!.scrollWidth,
		client: wrap.clientWidth,
		overflowX: getComputedStyle(wrap).overflowX
	}));
	expect(scroll <= client || ['auto', 'scroll'].includes(overflowX)).toBe(true);
});
