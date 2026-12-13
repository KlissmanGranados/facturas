import { expect, test, type Page } from '@playwright/test';
import { mockApi } from './fixtures/session';

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

const width = (viewport: { width: number } | null | undefined) => viewport?.width ?? 0;
const MAX_CARD_HEIGHT = 120;

async function cardHeights(page: Page, selector: string): Promise<number[]> {
	return page.locator(selector).evaluateAll((nodes) => nodes.map((node) => node.getBoundingClientRect().height));
}

test.describe('compact cards on phones', () => {
	test.beforeEach(({ viewport }) => {
		test.skip(width(viewport) >= 640, 'phone cards only');
	});

	test('invoice cards on /invoices are short and keep the client next to the number', async ({ page }) => {
		await page.goto('/invoices');
		const cards = page.locator('ul.cards > li');
		await expect(cards.first()).toBeVisible();
		for (const height of await cardHeights(page, 'ul.cards > li')) expect(height).toBeLessThanOrEqual(MAX_CARD_HEIGHT);
		// The list is newest first, so F-000001 is not the first card any more.
		const first = cards.filter({ has: page.getByRole('button', { name: 'F-000001', exact: true }) });
		const number = await first.getByRole('button', { name: 'F-000001', exact: true }).boundingBox();
		const client = await first.locator('.subtitle').boundingBox();
		expect(client!.y).toBeGreaterThanOrEqual(number!.y);
		expect(client!.y - (number!.y + number!.height)).toBeLessThan(16);
		await expect(first.locator('.subtitle')).toContainText('Corporación Internacional');
		expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
	});

	test('selection, opening the card and the more menu still work on a phone card', async ({ page }) => {
		await page.goto('/invoices');
		const first = page.locator('ul.cards > li').first();
		// Phone cards have no permanent checkbox (audit 1.3): selection starts with the "Seleccionar" button.
		await page.getByTestId('selection-start').click();
		await first.getByRole('checkbox').check();
		await expect(page.getByRole('region', { name: /1 seleccionada/ })).toBeVisible();
		await page.getByTestId('selection-done').click();
		await first.getByRole('button', { name: 'Más acciones' }).click();
		await expect(page.getByRole('menuitem', { name: /Editar/ })).toBeVisible();
		await page.keyboard.press('Escape');
		// The whole card opens the note (audit 3.6): there is no separate "Ver" button on phones.
		await first.locator('.subtitle').click();
		await expect(page.getByRole('dialog')).toBeVisible();
	});

	test('dashboard recent invoice cards are short', async ({ page }) => {
		await page.goto('/');
		const cards = page.locator('.recent ul.cards > li');
		await expect(cards.first()).toBeVisible();
		for (const height of await cardHeights(page, '.recent ul.cards > li')) expect(height).toBeLessThanOrEqual(MAX_CARD_HEIGHT);
	});

	test('client cards show their actions with visible text', async ({ page }) => {
		await page.goto('/clients');
		const first = page.locator('ul.cards > li').first();
		await expect(first).toBeVisible();
		const edit = first.getByRole('button', { name: 'Editar cliente' });
		await expect(edit).toBeVisible();
		expect(((await edit.textContent()) ?? '').trim()).toContain('Editar cliente');
		// The rest live behind one "Más acciones" menu instead of stacked buttons.
		await first.getByRole('button', { name: 'Más acciones' }).click();
		for (const name of ['Facturación automática', 'Ver sus notas', 'Eliminar cliente']) await expect(page.getByRole('menuitem', { name })).toBeVisible();
		expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
	});
});

test.describe('notas header', () => {
	test('below 900px the header has no Nueva nota de cobro and its actions share one row', async ({ page, viewport }) => {
		test.skip(width(viewport) >= 900, 'bottom nav only below 900px');
		await page.goto('/invoices');
		const header = page.locator('header.page-header');
		await expect(header.getByRole('link', { name: 'Ver exportaciones' })).toBeVisible();
		await expect(header.getByRole('button', { name: /Nueva nota de cobro/ })).toHaveCount(0);
		const tops = await header.locator('.actions').locator('a.btn:visible, button:visible').evaluateAll((nodes) => nodes.map((n) => n.getBoundingClientRect().top));
		expect(Math.max(...tops) - Math.min(...tops)).toBeLessThanOrEqual(4);
	});

	test('on desktop the header keeps Nueva nota de cobro', async ({ page, viewport }) => {
		test.skip(width(viewport) < 900, 'desktop only');
		await page.goto('/invoices');
		await expect(page.locator('header.page-header').getByRole('button', { name: /Nueva nota de cobro/ })).toBeVisible();
	});
});

test.describe('tables and client icons on larger screens', () => {
	test.beforeEach(({ viewport }) => {
		test.skip(width(viewport) < 640, 'tables only');
	});

	test('invoices and clients render tables', async ({ page }) => {
		await page.goto('/invoices');
		await expect(page.locator('tbody tr').first()).toBeVisible();
		await expect(page.locator('ul.cards')).toHaveCount(0);
		await page.goto('/clients');
		await expect(page.locator('tbody tr').first()).toBeVisible();
	});

	test('client row buttons have an accessible name and the icon-only one a title', async ({ page }) => {
		await page.goto('/clients');
		const row = page.locator('tbody tr').first();
		// The labelled edit button names itself; the icon-only "more" button carries its name as a tooltip.
		await expect(row.getByRole('button', { name: 'Editar cliente' })).toBeVisible();
		const more = row.getByRole('button', { name: 'Más acciones' });
		await expect(more).toBeVisible();
		await expect(more).toHaveAttribute('title', /\S/);
		await more.click();
		for (const name of ['Facturación automática', 'Ver sus notas']) await expect(page.getByRole('menuitem', { name })).toBeVisible();
	});
});

test.describe('header create button on phones', () => {
	test.beforeEach(({ viewport }) => {
		test.skip(width(viewport) >= 640, 'phone header only');
	});

	test('/payables keeps "Registrar nota de pago" and it opens a received invoice', async ({ page }) => {
		await page.goto('/payables');
		const button = page.getByRole('button', { name: 'Registrar nota de pago' });
		await expect(button).toBeVisible();
		await button.click();
		await expect(page).toHaveURL(/direction=received/);
	});

	test('/invoices shows no header "Nueva nota de cobro"', async ({ page }) => {
		await page.goto('/invoices');
		await expect(page.locator('tbody tr, ul.cards > li').first()).toBeVisible();
		await expect(page.getByRole('button', { name: 'Nueva nota de cobro' })).toBeHidden();
	});
});
