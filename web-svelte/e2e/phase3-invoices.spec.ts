import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

const desktopOnly = (viewport: { width: number } | null | undefined) => (viewport?.width ?? 0) < 900;

test.describe('editor on desktop', () => {
	test.beforeEach(({ viewport }) => {
		test.skip(desktopOnly(viewport), 'desktop polish');
	});

	test('the editor uses the same container width as the other pages', async ({ page, viewport }) => {
		test.skip((viewport?.width ?? 0) < 1280, 'the container only caps on wide screens');
		// `main#main` is the real page; the skeleton shown while the session resumes has its own `main`.
		await page.goto('/invoices');
		await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
		const list = (await page.locator('main#main').boundingBox())!;
		await page.goto('/editor');
		await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
		const editor = (await page.locator('main#main').boundingBox())!;
		expect(editor.width).toBeLessThanOrEqual(list.width + 1);
		const scroll = await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth);
		expect(scroll).toBe(true);
	});

	test('the currency select shows its full label and the description takes the free width', async ({ page, viewport }) => {
		test.skip((viewport?.width ?? 0) < 1280, 'two-pane layout');
		await page.goto('/editor');
		const select = page.locator('#editor-currency');
		await expect(select).toBeVisible();
		const fits = await select.evaluate((node: HTMLSelectElement) => {
			const label = node.selectedOptions[0].textContent ?? '';
			const probe = document.createElement('span');
			const style = getComputedStyle(node);
			probe.style.cssText = `position:absolute;visibility:hidden;white-space:pre;font:${style.font}`;
			probe.textContent = label;
			document.body.appendChild(probe);
			const needed = probe.getBoundingClientRect().width;
			probe.remove();
			const padding = parseFloat(style.paddingLeft) + parseFloat(style.paddingRight);
			return { needed, available: node.clientWidth - padding, scroll: node.scrollWidth, client: node.clientWidth };
		});
		expect(fits.needed, JSON.stringify(fits)).toBeLessThanOrEqual(fits.available + 24);
		const description = (await page.locator('[data-line="0"]').boundingBox())!;
		expect(description.width).toBeGreaterThanOrEqual(200);
	});

	test('a disabled save explains why', async ({ page }) => {
		// The account currency is VES, so a subtrahend in EUR can be neither the invoice's nor its rate currency.
		await page.route('**/api/v1/accounts/*/withholdings*', (route) =>
			route.fulfill({
				contentType: 'application/json',
				body: JSON.stringify([
					{ id: 7, name: 'Retención en euros', rate: 75, base: 'taxes', subtrahend: 10, subtrahend_currency_code: 'EUR', subtrahend_currency_symbol: '€', is_default: false, active: true }
				])
			})
		);
		await page.goto('/editor');
		const save = page.locator('.header-save').getByRole('button', { name: 'Guardar nota' });
		await expect(save).toBeEnabled();
		await expect(page.getByTestId('save-blocked-reason')).toHaveCount(0);
		await page.getByRole('checkbox', { name: /Retención en euros/ }).check();
		await expect(save).toBeDisabled();
		const reason = page.locator('.header-save').getByTestId('save-blocked-reason');
		await expect(reason).toBeVisible();
		await expect(reason).toContainText('sustraendo');
		const id = await reason.getAttribute('id');
		await expect(save).toHaveAttribute('aria-describedby', id!);
	});

	test('the header shows no create button or draft tab inside the editor', async ({ page }) => {
		await page.goto('/editor');
		const header = page.locator('header.nav-desktop');
		await expect(header.getByRole('button', { name: /Nueva nota de cobro/ })).toHaveCount(0);
		await expect(header.getByRole('link', { name: 'Borrador' })).toHaveCount(0);
	});

	test('editing an existing invoice keeps Notas current', async ({ page }) => {
		await page.goto('/invoices');
		const row = page.locator('tbody tr', { hasText: 'F-000001' }).first();
		await row.getByRole('button', { name: 'Más acciones' }).click();
		await page.getByRole('menuitem', { name: /Editar/ }).click();
		await expect(page).toHaveURL(/\/editor/);
		const header = page.locator('header.nav-desktop');
		await expect(header.getByRole('link', { name: 'Notas' })).toHaveAttribute('aria-current', 'page');
		await expect(header.getByRole('link', { name: 'Borrador' })).toHaveCount(0);
	});
});

test.describe('invoice list', () => {
	test.beforeEach(({ viewport }) => {
		test.skip(desktopOnly(viewport), 'desktop polish');
	});

	test('the sum label comes before the amount', async ({ page }) => {
		await page.goto('/invoices');
		const sum = page.locator('section.card .head .row', { hasText: 'Suma (' }).first();
		await expect(sum).toBeVisible();
		await expect(sum).toHaveText(/^\s*Suma \(VES\):\s+\S.*\d/);
	});

	test('the selection count and bulk actions appear only with a selection', async ({ page }) => {
		await page.goto('/invoices');
		await expect(page.locator('tbody tr').first()).toBeVisible();
		await expect(page.getByText(/seleccionada/)).toHaveCount(0);
		const header = page.locator('header.page-header');
		await expect(header.getByRole('button', { name: /Exportar/ })).toHaveCount(0);
		await page.locator('tbody tr').first().getByRole('checkbox').check();
		const bar = page.getByRole('region', { name: /seleccionada/ });
		await expect(bar).toBeVisible();
		await expect(bar.getByRole('button', { name: /Exportar/ })).toBeVisible();
	});
});

test('the detail modal has a single scroll area', async ({ page, viewport }) => {
	await page.setViewportSize({ width: viewport!.width, height: 520 });
	await page.goto('/invoices');
	await page.getByText('F-000001').first().click();
	const dialog = page.getByRole('dialog');
	await expect(dialog).toBeVisible();
	const scrollers = await dialog.evaluate((root) => {
		const found: string[] = [];
		for (const node of [root, ...root.querySelectorAll<HTMLElement>('*')]) {
			const overflow = getComputedStyle(node).overflowY;
			if ((overflow === 'auto' || overflow === 'scroll') && node.scrollHeight > node.clientHeight + 1) found.push(node.className || node.tagName);
		}
		return found;
	});
	expect(scrollers).toHaveLength(1);
});
