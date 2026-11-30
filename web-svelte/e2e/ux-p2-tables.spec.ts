import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test.beforeEach(async ({ page }) => {
	await mockApi(page);
	await page.setViewportSize({ width: 1280, height: 720 });
});

test.describe('desktop tables', () => {
	test('a sortable header sorts the rows and reports aria-sort', async ({ page }) => {
		await page.goto('/clients');
		const header = page.locator('thead th', { has: page.getByTestId('sort-name') });
		await expect(header).toHaveAttribute('aria-sort', 'none');
		await page.getByTestId('sort-name').click();
		await expect(header).toHaveAttribute('aria-sort', 'ascending');
		const names = await page.locator('tbody tr td:nth-child(1) .strong').allTextContents();
		expect(names).toEqual([...names].sort((a, b) => a.localeCompare(b, undefined, { sensitivity: 'base' })));
		await page.getByTestId('sort-name').click();
		await expect(header).toHaveAttribute('aria-sort', 'descending');
		await page.getByTestId('sort-name').click();
		await expect(header).toHaveAttribute('aria-sort', 'none');
	});

	test('the numeric column is right-aligned with tabular numerals', async ({ page }) => {
		await page.goto('/clients');
		const cell = page.locator('tbody tr').first().locator('td.end').first();
		await expect(cell).toHaveCSS('text-align', 'right');
		await expect(cell).toHaveCSS('font-variant-numeric', 'tabular-nums');
	});

	test('the table has a caption and a sticky, opaque header under the app header', async ({ page }) => {
		await page.goto('/clients');
		await expect(page.locator('table caption')).toHaveText('Listado de clientes');
		const th = page.locator('thead th').first();
		await expect(th).toHaveCSS('position', 'sticky');
		await expect(th).toHaveCSS('top', '57px');
		const background = await th.evaluate((node) => getComputedStyle(node).backgroundColor);
		expect(background).not.toBe('rgba(0, 0, 0, 0)');
	});

	test('client rows keep Editar visible and the rest behind Más acciones', async ({ page }) => {
		await page.goto('/clients');
		const row = page.locator('tbody tr').first();
		await expect(row.getByRole('button', { name: 'Editar cliente' })).toContainText('Editar');
		await expect(row.getByRole('button', { name: 'Más acciones' })).toBeVisible();
		await expect(row.getByRole('button', { name: 'Eliminar cliente' })).toHaveCount(0);
		await row.getByRole('button', { name: 'Más acciones' }).click();
		const items = page.getByRole('menuitem');
		await expect(items.last()).toContainText('Eliminar');
		await expect(page.getByRole('menuitem', { name: /Ver sus notas/ })).toBeVisible();
	});

	test('the table header text meets 4.5:1 contrast in the light theme', async ({ page }) => {
		await page.emulateMedia({ colorScheme: 'light' });
		await page.goto('/clients');
		await page.evaluate(() => document.documentElement.setAttribute('data-theme', 'light'));
		const ratio = await page.locator('thead th').first().evaluate((node) => {
			const parse = (value: string) => (value.match(/[\d.]+/g) ?? []).slice(0, 3).map(Number);
			const lum = ([r, g, b]: number[]) => {
				const f = (v: number) => ((v /= 255) <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
				return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
			};
			const style = getComputedStyle(node);
			const a = lum(parse(style.color));
			const b = lum(parse(style.backgroundColor));
			return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
		});
		expect(ratio).toBeGreaterThanOrEqual(4.5);
	});
});
