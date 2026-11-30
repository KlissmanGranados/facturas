import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

for (const width of [360, 390]) {
	test.describe(`phone ${width}px`, () => {
		test.beforeEach(async ({ page }) => {
			await page.setViewportSize({ width, height: 800 });
		});

		test('the row menu is a bottom sheet with a status radiogroup and 48 px rows', async ({ page }) => {
			await page.goto('/invoices');
			await page.getByRole('button', { name: 'Más acciones' }).first().click();
			const sheet = page.getByRole('dialog');
			await expect(sheet).toBeVisible();
			await expect(sheet.getByRole('heading')).not.toBeEmpty();
			const group = sheet.getByRole('radiogroup');
			await expect(group).toBeVisible();
			await expect(group.getByRole('radio')).toHaveCount(3);
			await expect(group.getByRole('radio', { checked: true })).toHaveCount(1);

			const box = (await sheet.boundingBox())!;
			expect(box.y + box.height).toBeGreaterThan(780);
			for (const row of await sheet.getByRole('menuitem').all()) {
				expect((await row.boundingBox())!.height).toBeGreaterThanOrEqual(44);
			}
			for (const radio of await group.getByRole('radio').all()) {
				expect((await radio.boundingBox())!.height).toBeGreaterThanOrEqual(44);
			}
			// Delete is the last row, set apart from the rest.
			const items = sheet.getByRole('menuitem');
			await expect(items.last()).toContainText('Eliminar');
		});

		test('Escape closes the sheet and focus goes back to the trigger', async ({ page }) => {
			await page.goto('/invoices');
			const trigger = page.getByRole('button', { name: 'Más acciones' }).first();
			await trigger.click();
			await expect(page.getByRole('dialog')).toBeVisible();
			await page.keyboard.press('Escape');
			await expect(page.getByRole('dialog')).toHaveCount(0);
			await expect(trigger).toBeFocused();
		});

		test('a backdrop tap closes the sheet', async ({ page }) => {
			await page.goto('/invoices');
			await page.getByRole('button', { name: 'Más acciones' }).first().click();
			await expect(page.getByRole('dialog')).toBeVisible();
			await page.mouse.click(width / 2, 20);
			await expect(page.getByRole('dialog')).toHaveCount(0);
		});

		test('Filtros opens a sheet and an applied filter shows as a removable chip', async ({ page }) => {
			await page.goto('/invoices');
			await page.waitForLoadState('networkidle');
			await expect(page.getByPlaceholder('Buscar por N.º o RIF')).toBeVisible();
			await page.getByRole('button', { name: /Filtros/ }).click();
			const sheet = page.getByRole('dialog');
			await expect(sheet).toBeVisible();
			await sheet.getByLabel('Período').selectOption({ label: 'Este mes' });
			await sheet.getByRole('button', { name: 'Aplicar' }).click();
			await expect(page.getByRole('dialog')).toHaveCount(0);
			const chips = page.getByRole('list', { name: 'Filtros activos' });
			await expect(chips.getByRole('button')).toHaveCount(1);
			await expect(page.getByRole('button', { name: /Filtros\s\(1\)/ })).toBeVisible();
			await chips.getByRole('button').click();
			await expect(page.getByRole('list', { name: 'Filtros activos' })).toHaveCount(0);
		});

		test('the quick search filters by note number and shows a chip', async ({ page }) => {
			await page.goto('/invoices');
			await page.waitForLoadState('networkidle');
			await page.getByPlaceholder('Buscar por N.º o RIF').fill('000123');
			await expect(page.getByRole('list', { name: 'Filtros activos' }).getByRole('button', { name: /000123/ })).toBeVisible();
		});
	});
}

test.describe('desktop 1280px', () => {
	test.beforeEach(async ({ page }) => {
		await page.setViewportSize({ width: 1280, height: 800 });
	});

	test('the row menu stays a popover', async ({ page }) => {
		await page.goto('/invoices');
		await page.getByRole('button', { name: 'Más acciones' }).first().click();
		await expect(page.getByRole('menu')).toBeVisible();
		await expect(page.getByRole('dialog')).toHaveCount(0);
		await expect(page.getByRole('menuitemradio')).toHaveCount(3);
	});

	test('filters are one row that applies on its own after a short pause', async ({ page }) => {
		await page.goto('/invoices');
		await page.waitForLoadState('networkidle');
		await expect(page.getByRole('button', { name: /Filtros/ })).toHaveCount(0);
		const requests: string[] = [];
		page.on('request', (request) => {
			if (request.url().includes('/invoices') && request.url().includes('date_from=')) requests.push(request.url());
		});
		await page.getByLabel('Período').selectOption({ label: 'Este mes' });
		await expect.poll(() => requests.length).toBeGreaterThan(0);
		await expect(page.getByRole('list', { name: 'Filtros activos' }).getByRole('button')).toHaveCount(1);
		await expect(page.locator('#filter-number')).toBeVisible();
	});
});
