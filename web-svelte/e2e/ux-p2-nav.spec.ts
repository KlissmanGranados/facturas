import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

for (const path of ['/invoices', '/payables']) {
	test(`${path} keeps the H1 "Notas" with the Cobrar/Pagar tablist and counts under it`, async ({ page }) => {
		await page.goto(path);
		const heading = page.getByRole('heading', { level: 1 });
		await expect(heading).toHaveText('Notas');
		const tablist = page.getByRole('tablist', { name: 'Tipo de nota' });
		await expect(tablist).toBeVisible();
		const tabs = tablist.getByRole('tab');
		await expect(tabs).toHaveCount(2);
		await expect(tabs.nth(0)).toContainText(/Cobrar\s*\d+/);
		await expect(tabs.nth(1)).toContainText(/Pagar\s*\d+/);
		const selected = path === '/invoices' ? 0 : 1;
		await expect(tabs.nth(selected)).toHaveAttribute('aria-selected', 'true');
		await expect(tabs.nth(1 - selected)).toHaveAttribute('aria-selected', 'false');
		const h1 = (await heading.boundingBox())!;
		const list = (await tablist.boundingBox())!;
		expect(list.y).toBeGreaterThanOrEqual(h1.y + h1.height - 1);
	});
}

test.describe('desktop', () => {
	test.skip(({ viewport }) => (viewport?.width ?? 0) < 1280, 'desktop header only');

	test('"+ Nueva" opens a menu with the three create options', async ({ page }) => {
		await page.goto('/');
		const header = page.locator('header.nav-desktop');
		const trigger = header.getByRole('button', { name: 'Nueva' });
		await expect(trigger).toContainText('Nueva');
		await trigger.click();
		const menu = page.getByRole('menu');
		await expect(menu.getByRole('menuitem')).toHaveText(['Nota de cobro', 'Nota de pago', 'Cliente']);
		await menu.getByRole('menuitem', { name: 'Nota de pago' }).click();
		await expect(page).toHaveURL(/\/editor\?direction=received/);
	});
});

for (const width of [360, 390]) {
	test.describe(`phone ${width}px`, () => {
		test.beforeEach(async ({ page }) => {
			await page.setViewportSize({ width, height: 800 });
		});

		test('bottom-nav "Nueva" opens a create sheet that remembers the last one used', async ({ page }) => {
			await page.goto('/');
			const bottom = page.locator('nav.bottom-nav');
			await bottom.getByRole('button', { name: 'Nueva' }).click();
			const sheet = page.getByRole('dialog', { name: 'Crear' });
			await expect(sheet.getByRole('menuitem')).toHaveText([/Nota de cobro/, /Nota de pago/, /Cliente/]);
			await sheet.getByRole('menuitem', { name: /Nota de pago/ }).click();
			await expect(page).toHaveURL(/\/editor\?direction=received/);

			await page.goto('/');
			await bottom.getByRole('button', { name: 'Nueva' }).click();
			await expect(page.getByRole('dialog', { name: 'Crear' }).getByRole('menuitem')).toHaveText([/Nota de pago/, /Nota de cobro/, /Cliente/]);
		});
	});
}
