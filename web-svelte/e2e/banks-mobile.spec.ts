import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

const mobile = (page: import('@playwright/test').Page) => (page.viewportSize()?.width ?? 0) < 768;

test.beforeEach(async ({ page }) => {
	await mockApi(page);
	await page.goto('/banks');
	await expect(page.getByText('Banesco operaciones principales').first()).toBeVisible();
});

test('phones show the sections as tabs, one panel at a time', async ({ page }) => {
	test.skip(!mobile(page), 'tabs are mobile only');
	const tabs = page.getByRole('tablist');
	await expect(tabs).toBeVisible();
	const names = ['Cuentas', 'Importaciones', 'Sincronización', 'Movimientos'];
	for (const name of names) await expect(tabs.getByRole('tab', { name })).toBeVisible();
	await expect(tabs.getByRole('tab', { name: 'Cuentas' })).toHaveAttribute('aria-selected', 'true');
	await expect(page.getByRole('tabpanel')).toHaveCount(1);

	await tabs.getByRole('tab', { name: 'Importaciones' }).click();
	await expect(page.getByRole('tabpanel')).toHaveCount(1);
	await expect(page.getByRole('tabpanel').getByText('estado-de-cuenta-banesco')).toBeVisible();
	// The selected account stays obvious in every tab.
	await expect(page.getByText('Banesco operaciones principales').first()).toBeVisible();

	await page.getByRole('tab', { name: 'Importaciones' }).focus();
	await page.keyboard.press('ArrowRight');
	await expect(page.getByRole('tab', { name: 'Sincronización' })).toHaveAttribute('aria-selected', 'true');
	await expect(page.getByRole('tabpanel').getByRole('heading', { name: 'Sincronización automática' })).toBeVisible();
	await page.keyboard.press('ArrowRight');
	await expect(page.getByRole('tab', { name: 'Movimientos' })).toHaveAttribute('aria-selected', 'true');
	await expect(page.getByRole('tabpanel').getByText('cliente número 1 por').first()).toBeVisible();
	await page.keyboard.press('ArrowLeft');
	await expect(page.getByRole('tab', { name: 'Sincronización' })).toHaveAttribute('aria-selected', 'true');
	await page.keyboard.press('ArrowLeft');
	await expect(page.getByRole('tab', { name: 'Importaciones' })).toHaveAttribute('aria-selected', 'true');
	await page.keyboard.press('End');
	await expect(page.getByRole('tab', { name: 'Movimientos' })).toHaveAttribute('aria-selected', 'true');
	await page.keyboard.press('Home');
	await expect(page.getByRole('tab', { name: 'Cuentas' })).toHaveAttribute('aria-selected', 'true');
});

test('desktop uses the same tabs, one panel at a time', async ({ page }) => {
	test.skip(mobile(page), 'desktop only');
	const tabs = page.getByRole('tablist');
	await expect(tabs).toBeVisible();
	await expect(page.getByRole('tabpanel')).toHaveCount(1);
	await expect(page.getByRole('heading', { name: 'Cuentas bancarias' })).toBeVisible();
	for (const [tab, heading] of [
		['Importaciones', /Historial de importaciones/],
		['Sincronización', 'Sincronización automática'],
		['Movimientos', 'Movimientos']
	] as const) {
		await tabs.getByRole('tab', { name: tab }).click();
		await expect(page.getByRole('tabpanel')).toHaveCount(1);
		await expect(page.getByRole('heading', { name: heading })).toBeVisible();
	}
});

test('movement filters start collapsed and expand on demand', async ({ page }) => {
	test.skip(!mobile(page), 'collapsible filters are mobile only');
	await page.getByRole('tab', { name: 'Movimientos' }).click();
	const toggle = page.getByRole('button', { name: /Filtros/ });
	await expect(toggle).toHaveAttribute('aria-expanded', 'false');
	await expect(page.getByLabel('Referencia o descripción')).toHaveCount(0);
	await toggle.click();
	await expect(toggle).toHaveAttribute('aria-expanded', 'true');
	await page.getByLabel('Referencia o descripción').fill('cliente');
	await page.getByRole('button', { name: 'Buscar' }).click();
	await toggle.click();
	await expect(toggle).toContainText('1');
});

test('movement rows are compact and the page does not scroll sideways', async ({ page }) => {
	test.skip(!mobile(page), 'compact rows are mobile only');
	await page.getByRole('tab', { name: 'Movimientos' }).click();
	const rows = page.getByRole('tabpanel').locator('li');
	await expect(rows.first()).toBeVisible();
	const count = await rows.count();
	expect(count).toBeGreaterThan(0);
	for (let index = 0; index < count; index++) {
		const box = await rows.nth(index).boundingBox();
		expect(box?.height ?? 999, `row ${index}`).toBeLessThanOrEqual(110);
	}
	const checkbox = await page.getByRole('checkbox', { name: 'Seleccionar fila' }).first().evaluate((node) => {
		const box = (node.closest('label') ?? node).getBoundingClientRect();
		return { width: box.width, height: box.height };
	});
	expect(checkbox.width).toBeGreaterThanOrEqual(40);
	expect(checkbox.height).toBeGreaterThanOrEqual(40);
	const metrics = await page.evaluate(() => ({ scroll: document.documentElement.scrollWidth, client: document.documentElement.clientWidth }));
	expect(metrics.scroll).toBeLessThanOrEqual(metrics.client);
});

test('phone account cards stretch their actions to the card width and the primary actions keep clear of the list', async ({ page }) => {
	test.skip(!mobile(page), 'phone layout only');
	const card = page.locator('.accounts-card');
	const newAccount = card.getByRole('button', { name: 'Nueva cuenta bancaria' });
	const cardBox = (await card.boundingBox())!;
	const newBox = (await newAccount.boundingBox())!;
	const item = card.locator('li').first();
	expect((await item.boundingBox())!.y - (newBox.y + newBox.height)).toBeGreaterThanOrEqual(12);
	const edit = (await item.getByRole('button', { name: 'Editar' }).boundingBox())!;
	const footer = (await item.locator('.actions').boundingBox())!;
	expect(edit.width).toBeGreaterThan(footer.width * 0.6);
	expect(footer.x + footer.width).toBeLessThanOrEqual(cardBox.x + cardBox.width);

	await page.getByRole('tab', { name: 'Importaciones' }).click();
	const panel = page.getByRole('tabpanel');
	const importButton = (await panel.getByRole('button', { name: 'Importar estado de cuenta' }).boundingBox())!;
	const firstImport = (await panel.locator('section.card li').first().boundingBox())!;
	expect(firstImport.y - (importButton.y + importButton.height)).toBeGreaterThanOrEqual(12);
});
