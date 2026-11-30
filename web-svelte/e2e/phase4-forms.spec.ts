import { expect, test, type Page } from '@playwright/test';
import { mockApi } from './fixtures/session';

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

const narrow = (viewport: { width: number } | null | undefined) => (viewport?.width ?? 0) < 900;

async function openPreview(page: Page) {
	await page.goto('/editor');
	await page.locator('[data-line="0"]').fill('Servicios profesionales de consultoría y desarrollo de software');
	await page.locator('.action-bar').getByRole('button', { name: 'Vista previa' }).click();
	await expect(page.locator('.sheet .items')).toBeVisible();
}

test.describe('invoice preview on narrow screens', () => {
	test.beforeEach(({ viewport }) => {
		test.skip((viewport?.width ?? 0) >= 640, 'phone widths only');
	});

	test('the items table breaks only at spaces and the page does not overflow', async ({ page }) => {
		await openPreview(page);
		const styles = await page.locator('.sheet .description').first().evaluate((node) => {
			const style = getComputedStyle(node);
			return { wordBreak: style.wordBreak, wrap: style.overflowWrap };
		});
		expect(styles.wordBreak).not.toBe('break-all');
		expect(styles.wrap).not.toBe('anywhere');
		expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
	});

	test('the amount header is visible or reachable by the table scroll', async ({ page }) => {
		await openPreview(page);
		const header = page.locator('.sheet .items th.num').last();
		await header.scrollIntoViewIfNeeded();
		const box = (await header.boundingBox())!;
		const sheet = (await page.locator('.sheet').boundingBox())!;
		expect(box.x + box.width).toBeLessThanOrEqual(sheet.x + sheet.width + 1);
		expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
	});
});

test.describe('editor action bar on mobile', () => {
	test.beforeEach(({ viewport }) => {
		test.skip(!narrow(viewport), 'mobile action bar');
	});

	test('the switch labels render on one line', async ({ page }) => {
		await page.goto('/editor');
		for (const name of ['Editar', 'Vista previa']) {
			const button = page.locator('.action-bar').getByRole('button', { name });
			const lines = await button.evaluate((node) => {
				const style = getComputedStyle(node);
				const lineHeight = parseFloat(style.lineHeight) || parseFloat(style.fontSize) * 1.2;
				const range = document.createRange();
				range.selectNodeContents(node);
				return range.getBoundingClientRect().height / lineHeight;
			});
			expect(lines, name).toBeLessThanOrEqual(1.5);
		}
	});

	test('the currency select spans the details card', async ({ page }) => {
		await page.goto('/editor');
		const select = (await page.locator('#editor-currency').boundingBox())!;
		const card = (await page.locator('#editor-currency').locator('xpath=ancestor::section[1]').boundingBox())!;
		// The currencies sit in the "Conversión" fieldset (its own padding takes a few more px). From a 560 px container
		// they go side by side by design, so each one then takes about half the card instead of all of it.
		if (card.width < 640) expect(select.width).toBeGreaterThanOrEqual(card.width - 80);
		else expect(select.width).toBeGreaterThanOrEqual((card.width - 80) / 2 - 20);
	});
});

test.describe('settings save bar', () => {
	test.beforeEach(async ({ page }) => {
		await page.goto('/settings');
		await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
	});

	test('appears only with unsaved issuer changes and hides on undo and on save', async ({ page }) => {
		const bar = page.getByTestId('save-bar');
		await expect(bar).toHaveCount(0);
		const name = page.getByLabel('Nombre o razón social');
		await name.scrollIntoViewIfNeeded();
		await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
		await name.fill('Otra empresa, C.A.');
		await expect(bar).toBeVisible();
		await expect(bar).toBeInViewport();
		await expect(bar.getByText('Cambios sin guardar')).toBeVisible();
		await bar.getByRole('button', { name: 'Deshacer' }).click();
		await expect(bar).toHaveCount(0);
		await name.fill('Otra empresa, C.A.');
		await page.route('**/api/v1/accounts/*/settings', (route) =>
			route.request().method() === 'GET' ? route.fallback() : route.fulfill({ contentType: 'application/json', body: JSON.stringify({ currency_code: 'VES', currency_symbol: 'Bs.', theme: 'dark', locale: 'es', issuer_name: 'Otra empresa, C.A.', issuer_document: 'J-12345678-9', issuer_address: '', issuer_phone: '', issuer_email: '' }) })
		);
		await bar.getByRole('button', { name: 'Guardar cambios' }).click();
		await expect(bar).toHaveCount(0);
	});

	test('the last issuer field can be scrolled fully above the bar', async ({ page }) => {
		await page.getByLabel('Nombre o razón social').fill('Otra empresa, C.A.');
		const bar = page.getByTestId('save-bar');
		await expect(bar).toBeVisible();
		const last = page.locator('fieldset input, fieldset textarea').last();
		await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight));
		const field = (await last.boundingBox())!;
		const barBox = (await bar.boundingBox())!;
		expect(field.y + field.height).toBeLessThanOrEqual(barBox.y);
	});

	test('the theme toggle does not show it', async ({ page }) => {
		await page.getByRole('button', { name: /Claro/ }).click();
		await expect(page.getByTestId('save-bar')).toHaveCount(0);
	});

	test('the issuer address is a textarea', async ({ page }) => {
		const address = page.getByLabel('Dirección');
		await expect(address).toHaveJSProperty('tagName', 'TEXTAREA');
		await expect(address).toHaveValue(/Avenida Principal/);
	});
});
