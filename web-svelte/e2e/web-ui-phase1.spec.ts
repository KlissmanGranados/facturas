import { expect, test, type Locator, type Page } from '@playwright/test';
import { mockApi } from './fixtures/session';

const API = '**/api/v1/**';
const phone = (page: Page) => (page.viewportSize()?.width ?? 0) < 768;

type Box = { x: number; y: number; width: number; height: number };
const box = async (locator: Locator): Promise<Box> => (await locator.boundingBox())!;
const intersects = (a: Box, b: Box) => a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;
const inside = (inner: Box, outer: Box) => inner.x >= outer.x - 0.5 && inner.y >= outer.y - 0.5 && inner.x + inner.width <= outer.x + outer.width + 0.5 && inner.y + inner.height <= outer.y + outer.height + 0.5;

/** A default withholding whose subtrahend (EUR) can be neither the invoice's nor its rate currency: the form starts blocked. */
async function blockedFromTheStart(page: Page) {
	await page.route('**/api/v1/accounts/*/withholdings*', (route) =>
		route.fulfill({
			contentType: 'application/json',
			body: JSON.stringify([
				{ id: 7, name: 'Retención en euros', rate: 75, base: 'taxes', subtrahend: 10, subtrahend_currency_code: 'EUR', subtrahend_currency_symbol: '€', is_default: true, active: true }
			])
		})
	);
}

/** Delays every GET so the first paint happens while data is still loading. */
async function slowApi(page: Page, ms: number) {
	await page.route(API, async (route) => {
		if (route.request().method() === 'GET') await new Promise((done) => setTimeout(done, ms));
		await route.fallback();
	});
}

test.describe('S1/S2 editor action bar on phones', () => {
	test.beforeEach(async ({ page }) => {
		test.skip(!phone(page), 'the fixed action bar is a phone layout');
		await mockApi(page);
		await blockedFromTheStart(page);
		await page.goto('/editor');
		await expect(page.locator('.action-bar')).toBeVisible();
	});

	test('a pristine new note shows no blocked reason', async ({ page }) => {
		await expect(page.getByTestId('save-blocked-reason')).toHaveCount(0);
		await expect(page.locator('.alert')).toHaveCount(0);
	});

	test('saving while blocked reveals the reason without overlapping the button, which stays readable', async ({ page }) => {
		const save = page.locator('.action-bar').getByRole('button', { name: 'Guardar nota' });
		await expect(save).toBeVisible();
		let requests = 0;
		page.on('request', (request) => request.method() === 'POST' && requests++);
		await save.click();
		const reason = page.locator('.action-bar').getByTestId('save-blocked-reason');
		await expect(reason).toBeVisible();
		await expect(reason).toContainText('sustraendo');
		const button = await box(save);
		expect(button.height).toBeGreaterThanOrEqual(44);
		expect(button.width).toBeGreaterThanOrEqual(110);
		expect(intersects(button, await box(reason))).toBe(false);
		const clipped = await save.evaluate((node) => node.scrollWidth > node.clientWidth + 1);
		expect(clipped).toBe(false);
		expect(requests).toBe(0);
		await expect(save).toBeDisabled();
	});

	test('the reason also appears once the user touches the invoice', async ({ page }) => {
		await page.locator('[data-line="0"]').fill('Consulting');
		await expect(page.locator('.action-bar').getByTestId('save-blocked-reason')).toBeVisible();
	});
});

test.describe('S2 editor on desktop', () => {
	test('a pristine blocked form is quiet and a save attempt explains why', async ({ page }) => {
		test.skip((page.viewportSize()?.width ?? 0) < 900, 'desktop header');
		await mockApi(page);
		await blockedFromTheStart(page);
		await page.goto('/editor');
		const save = page.locator('.header-save').getByRole('button', { name: 'Guardar nota' });
		await expect(save).toBeVisible();
		await expect(page.getByTestId('save-blocked-reason')).toHaveCount(0);
		await save.click();
		await expect(page.locator('.header-save').getByTestId('save-blocked-reason')).toContainText('sustraendo');
	});
});

test.describe('S3 loading states', () => {
	test('Inicio shows skeletons, not zeros, until the data arrives', async ({ page }) => {
		await mockApi(page);
		await slowApi(page, 1200);
		await page.goto('/');
		await expect(page.getByTestId('skeleton').first()).toBeVisible();
		await expect(page.locator('main')).not.toContainText('$0,00');
		await expect(page.getByTestId('skeleton')).toHaveCount(0, { timeout: 10_000 });
		await expect(page.locator('main')).toContainText('Notas de cobro del mes');
	});

	test('the invoice list shows a skeleton instead of the empty state while loading', async ({ page }) => {
		await mockApi(page);
		await slowApi(page, 1200);
		await page.goto('/invoices');
		await expect(page.getByTestId('skeleton').first()).toBeVisible();
		await expect(page.locator('main')).not.toContainText('Aún no hay');
		await expect(page.getByTestId('skeleton')).toHaveCount(0, { timeout: 10_000 });
	});

	test('Compartir shows a skeleton before the readers arrive', async ({ page }) => {
		await mockApi(page);
		await slowApi(page, 1200);
		await page.goto('/sharing');
		await expect(page.getByTestId('skeleton').first()).toBeVisible();
		await expect(page.locator('main')).not.toContainText('Tu cuenta no está compartida');
	});

	test('a resolved empty load shows the empty state', async ({ page }) => {
		await mockApi(page);
		await page.route('**/api/v1/accounts/*/invoices*', (route) => route.fulfill({ contentType: 'application/json', body: '[]' }));
		await page.goto('/invoices');
		await expect(page.locator('main')).toContainText('Aún no hay');
		await expect(page.getByTestId('skeleton')).toHaveCount(0);
	});
});

test.describe('S4 desktop navigation', () => {
	for (const width of [900, 1000, 1100, 1209, 1300]) {
		for (const withDraft of [false, true]) {
			test(`no nav item is clipped or hidden at ${width}px${withDraft ? ' with a draft tab' : ''}`, async ({ page }, info) => {
				test.skip(info.project.name !== '1280', 'sets its own widths');
				await mockApi(page);
				await page.setViewportSize({ width, height: 800 });
				const header = page.locator('header.nav-desktop');
				const nav = header.locator('nav');
				if (withDraft) {
					// Leaving a dirty new draft asks to discard it, so the surviving draft is an invoice being edited.
					await page.goto('/invoices');
					await page.waitForLoadState('networkidle');
					// The invoice detail's "Editar" button avoids the toggle-prone row menu.
					const view = page.locator('tbody tr', { hasText: 'F-000001' }).first().getByRole('button', { name: 'Ver', exact: true });
					await expect(view).toBeVisible();
					await view.click();
					await page.getByRole('dialog').getByRole('button', { name: /Editar/ }).click();
					await expect(page).toHaveURL(/\/editor/);
					await nav.getByRole('link', { name: 'Notas', exact: true }).click();
					await expect(nav.getByRole('link', { name: /Nota de cobro F-000001/ })).toBeVisible();
					await page.setViewportSize({ width, height: 800 });
				} else await page.goto('/');
				await expect(nav).toBeVisible();
				const items = nav.locator(':scope > a, :scope > div > button, :scope > button');
				const count = await items.count();
				expect(count).toBeGreaterThanOrEqual(withDraft ? 7 : 6);
				const create = await box(header.getByRole('button', { name: 'Nueva nota de cobro' }));
				expect(create.x + create.width).toBeLessThanOrEqual(width);
				for (let index = 0; index < count; index++) {
					const item = items.nth(index);
					await expect(item).toBeVisible();
					const itemBox = await box(item);
					expect(itemBox.x, `item ${index} left`).toBeGreaterThanOrEqual(0);
					expect(itemBox.x + itemBox.width, `item ${index} must end before the create button at ${width}`).toBeLessThanOrEqual(create.x + 0.5);
					// The draft tab is the one dynamic title: it may end in an ellipsis, with its full text in the tooltip.
					if (await item.evaluate((node) => node.classList.contains('draft-tab'))) {
						await expect(item).toHaveAttribute('title', /F-000001/);
						continue;
					}
					const clipped = await item.evaluate((node) => node.scrollWidth > node.clientWidth + 1);
					expect(clipped, `item ${index} text clipped`).toBe(false);
				}
				await expect(nav.getByRole('link', { name: 'Configuración' })).toBeVisible();
				const overflow = await header.locator('.nav-inner').evaluate((node) => ({ scroll: node.scrollWidth, client: node.clientWidth }));
				expect(overflow.scroll).toBeLessThanOrEqual(overflow.client);
			});
		}
	}
});

test.describe('S5/S6 phone cards', () => {
	test.beforeEach(({ page }) => test.skip(!phone(page), 'phone cards'));

	test('bank account card buttons stay inside the card', async ({ page }) => {
		await mockApi(page);
		await page.goto('/banks');
		await expect(page.getByText('Banesco operaciones principales').first()).toBeVisible();
		const card = page.locator('.accounts-card li.item').first();
		const cardBox = await box(card);
		const buttons = card.getByRole('button');
		const count = await buttons.count();
		expect(count).toBeGreaterThanOrEqual(2);
		for (let index = 0; index < count; index++) {
			expect(inside(await box(buttons.nth(index)), cardBox), `button ${index} inside the card`).toBe(true);
		}
	});

	test('the date and the amount of an invoice card are visibly apart', async ({ page }) => {
		await mockApi(page);
		await page.goto('/invoices');
		const card = page.locator('li.item.compact').first();
		await expect(card).toBeVisible();
		// A wide amount is the case that used to touch the date.
		await card.locator('.amounts > *').first().evaluate((node) => (node.textContent = 'Bs 1.276.005,38'));
		const meta = await box(card.locator('.meta'));
		const amount = await box(card.locator('.amounts'));
		const date = await box(card.locator('.meta > *').first());
		const figure = await box(card.locator('.amounts > *').first());
		expect(intersects(date, figure)).toBe(false);
		const sameRow = date.y < figure.y + figure.height && figure.y < date.y + date.height;
		if (sameRow) expect(figure.x - (date.x + date.width), 'gap between date and amount').toBeGreaterThanOrEqual(8);
		const cardBox = await box(card);
		expect(inside(date, cardBox) && inside(figure, cardBox) && inside(meta, cardBox) && inside(amount, cardBox)).toBe(true);
		for (const button of await card.locator('.foot').getByRole('button').all()) expect(inside(await box(button), cardBox)).toBe(true);
	});
});
