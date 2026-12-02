import { expect, test, type Page } from '@playwright/test';
import { PLAIN_USER } from './fixtures/data';
import { mockApi } from './fixtures/session';

const phone = (page: Page) => (page.viewportSize()?.width ?? 0) < 768;
const desktop = (page: Page) => (page.viewportSize()?.width ?? 0) >= 900;

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

test.describe('S14 editor actions stay reachable', () => {
	test('desktop: Save stays in the viewport after scrolling to the bottom', async ({ page }) => {
		test.skip(!desktop(page), 'desktop header actions');
		await page.goto('/editor');
		await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
		await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight));
		await expect(page.getByRole('button', { name: 'Guardar nota' }).first()).toBeInViewport();
		await expect(page.getByRole('button', { name: 'Cancelar' })).toBeInViewport();
	});

	test('phone: Cancel does not take a full row', async ({ page }) => {
		test.skip(!phone(page), 'phone layout');
		await page.goto('/editor');
		const cancel = page.getByRole('button', { name: 'Cancelar' }).first();
		await expect(cancel).toBeVisible();
		const box = (await cancel.boundingBox())!;
		expect(box.width).toBeLessThan(page.viewportSize()!.width * 0.6);
		// The Phase 1 action bar keeps the save button at touch size.
		const save = page.locator('.action-bar').getByRole('button', { name: 'Guardar nota' });
		expect((await save.boundingBox())!.height).toBeGreaterThanOrEqual(44);
	});
});

test.describe('S15 banks tabs at every width', () => {
	test('tablist is visible and shows one panel at a time', async ({ page }) => {
		await page.goto('/banks');
		const tabs = page.getByRole('tablist');
		await expect(tabs).toBeVisible();
		await expect(page.getByRole('tabpanel')).toHaveCount(1);
		await expect(page.getByRole('heading', { name: 'Cuentas bancarias' })).toBeVisible();
		await expect(page.getByRole('heading', { name: 'Sincronización automática' })).toBeHidden();
		await tabs.getByRole('tab', { name: 'Movimientos' }).click();
		await expect(page.getByRole('tab', { name: 'Movimientos' })).toHaveAttribute('aria-selected', 'true');
		await expect(page.getByRole('heading', { name: 'Cuentas bancarias' })).toBeHidden();
		await expect(page).toHaveURL(/tab=movements/);
		await page.reload();
		await expect(page.getByRole('tab', { name: 'Movimientos' })).toHaveAttribute('aria-selected', 'true');
	});

	test('the selected tab is fully in view in the strip', async ({ page }) => {
		await page.goto('/banks');
		const tabs = page.getByRole('tablist');
		await tabs.getByRole('tab', { name: 'Movimientos' }).click();
		const strip = (await tabs.boundingBox())!;
		const tab = (await tabs.getByRole('tab', { name: 'Movimientos' }).boundingBox())!;
		expect(tab.x).toBeGreaterThanOrEqual(strip.x - 0.5);
		expect(tab.x + tab.width).toBeLessThanOrEqual(strip.x + strip.width + 0.5);
	});
});

test('S16 issuer data comes right after appearance, before security', async ({ page }) => {
	await page.goto('/settings');
	await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
	const titles = await page.locator('h2.section-title').allTextContents();
	const appearance = titles.findIndex((title) => /Apariencia/.test(title));
	const issuer = titles.findIndex((title) => /Datos del emisor/.test(title));
	expect(appearance).toBeGreaterThanOrEqual(0);
	expect(issuer).toBe(appearance + 1);
});

test.describe('S17 client actions', () => {
	test('phone: one overflow menu replaces the stacked buttons', async ({ page }) => {
		test.skip(!((page.viewportSize()?.width ?? 0) < 640), 'phone cards');
		await page.goto('/clients');
		const card = page.locator('li').filter({ hasText: 'Editar' }).first();
		await expect(page.getByRole('button', { name: 'Más acciones' }).first()).toBeVisible();
		await expect(page.getByRole('button', { name: 'Eliminar cliente' })).toHaveCount(0);
		await page.getByRole('button', { name: 'Más acciones' }).first().click();
		await expect(page.getByRole('menuitem', { name: /Facturación automática/ })).toBeVisible();
		await expect(page.getByRole('menuitem', { name: /Ver sus notas/ })).toBeVisible();
		await expect(page.getByRole('menuitem', { name: /Eliminar/ })).toBeVisible();
		await expect(card).toBeVisible();
	});

	test('desktop: icon buttons carry a label and a tooltip', async ({ page }) => {
		test.skip((page.viewportSize()?.width ?? 0) < 640, 'desktop table');
		await page.goto('/clients');
		const row = page.locator('tbody tr').first();
		await expect(row).toBeVisible();
		const buttons = row.getByRole('button');
		const count = await buttons.count();
		expect(count).toBeGreaterThan(0);
		for (let index = 0; index < count; index++) {
			const button = buttons.nth(index);
			expect(await button.getAttribute('aria-label')).toBeTruthy();
			// A button with visible text names itself; only the icon-only ones need a tooltip.
			const labelled = ((await button.textContent()) ?? '').trim() !== '';
			if (!labelled) expect(await button.evaluate((node) => (node.getAttribute('title') ?? node.parentElement?.getAttribute('title') ?? ''))).toBeTruthy();
		}
	});
});

test.describe('S18 administration link', () => {
	test('non-admin sees Compartir as a direct link', async ({ page }) => {
		test.skip(!desktop(page), 'desktop nav');
		await page.route('**/api/v1/me', (route) => route.fulfill({ contentType: 'application/json', body: JSON.stringify(PLAIN_USER) }));
		await page.goto('/');
		const nav = page.getByRole('navigation', { name: /principal/i }).first();
		await expect(nav.getByRole('link', { name: 'Compartir' })).toBeVisible();
		await expect(nav.getByRole('button', { name: 'Administración' })).toHaveCount(0);
	});

	test('an admin-granted user in their account also sees Compartir as a direct link; Administration is a separate context', async ({ page }) => {
		test.skip(!desktop(page), 'desktop nav');
		await page.goto('/');
		const nav = page.getByRole('navigation', { name: /principal/i }).first();
		await expect(nav.getByRole('link', { name: 'Compartir' })).toBeVisible();
		await expect(nav.getByRole('link', { name: 'Usuarios' })).toHaveCount(0);
		await expect(nav.getByRole('button', { name: 'Administración' })).toHaveCount(0);
	});
});

test('S19 phone headers are compact', async ({ page }) => {
	test.skip(!((page.viewportSize()?.width ?? 0) < 640), 'phone headers');
	await page.goto('/invoices');
	// Phones no longer open with a filter card: the one-line search bar (audit 1.4) is the first content after the header.
	const bar = page.locator('.filter-bar');
	await expect(bar).toBeVisible();
	expect((await bar.boundingBox())!.y).toBeLessThanOrEqual(220);
	// ...and the first note card is already within the first screen.
	const first = page.locator('ul.cards > li').first();
	await expect(first).toBeVisible();
	expect((await first.boundingBox())!.y).toBeLessThan(page.viewportSize()!.height);
});

test('S20 detail sheet shows the Importe column without scrolling on phones', async ({ page }) => {
	test.skip(!((page.viewportSize()?.width ?? 0) < 640), 'phone modal');
	await page.goto('/invoices');
	await page.getByText('F-000001').first().click();
	const dialog = page.getByRole('dialog');
	const sheet = (await dialog.locator('.sheet').boundingBox())!;
	const header = (await dialog.getByRole('columnheader', { name: /IMPORTE/ }).boundingBox())!;
	expect(header.x).toBeGreaterThanOrEqual(sheet.x);
	expect(header.x + header.width).toBeLessThanOrEqual(sheet.x + sheet.width + 0.5);
	const cell = (await dialog.locator('table.items tbody tr').first().locator('td').last().boundingBox())!;
	expect(cell.x + cell.width).toBeLessThanOrEqual(sheet.x + sheet.width + 0.5);
	expect(await dialog.locator('.items-scroll').evaluate((node) => node.scrollWidth <= node.clientWidth + 1)).toBe(true);
});
