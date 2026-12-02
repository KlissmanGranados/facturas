import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test('at 1280 the preview collapses, the form widens and the choice survives a reload', async ({ page }) => {
	await page.setViewportSize({ width: 1280, height: 900 });
	await mockApi(page);
	await page.goto('/editor');
	const form = page.locator('.panes .form');
	const preview = page.locator('#editor-preview');
	await expect(preview).toBeVisible();
	const before = (await form.boundingBox())!.width;
	await page.getByTestId('preview-collapse').click();
	await expect(preview).toBeHidden();
	await expect.poll(async () => (await form.boundingBox())!.width).toBeGreaterThan(before + 100);
	await page.reload();
	await expect(page.locator('.panes .form')).toBeVisible();
	await expect(page.locator('#editor-preview')).toBeHidden();
	await page.getByTestId('preview-collapse').click();
	await expect(page.locator('#editor-preview')).toBeVisible();
});

test('at 360 an item line gives the price more room than the quantity and a 44 px remove button', async ({ page }) => {
	await page.setViewportSize({ width: 360, height: 800 });
	await mockApi(page);
	await page.goto('/editor');
	const line = page.locator('.lines .line:not(.head)').first();
	await expect(line).toBeVisible();
	const quantity = await line.getByLabel('Cant.').boundingBox();
	const price = await line.getByLabel('Precio unit.').boundingBox();
	expect(quantity!.width).toBeLessThan(price!.width);
	const remove = await line.getByRole('button', { name: 'Quitar línea' }).boundingBox();
	expect(remove!.width).toBeGreaterThanOrEqual(44);
	expect(remove!.height).toBeGreaterThanOrEqual(44);
	const scroll = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
	expect(scroll).toBeLessThanOrEqual(0);
});

test('at 360 the live total follows the first price and the save button flags unsaved changes', async ({ page }) => {
	await page.setViewportSize({ width: 360, height: 800 });
	await mockApi(page);
	await page.goto('/editor');
	const live = page.getByTestId('editor-live-total');
	await expect(live).toHaveAttribute('aria-live', 'polite');
	await expect(live).toContainText('0,00');
	await expect(page.getByTestId('save-unsaved-dot')).toHaveCount(0);
	const line = page.locator('.lines .line:not(.head)').first();
	// Lines without a description are not billable, so the total only counts once the line is described.
	await line.locator('input.input').first().fill('Servicio');
	const price = line.getByLabel('Precio unit.');
	await price.fill('150');
	await price.blur();
	await expect(live).toHaveText(/Total.*[1-9]/);
	await expect(page.getByTestId('save-unsaved-dot')).toBeVisible();
});

for (const width of [1280, 1440, 1920]) {
	test(`at ${width} the preview sheet fits its column without clipping`, async ({ page }) => {
		await page.setViewportSize({ width, height: 900 });
		await mockApi(page);
		await page.goto('/editor');
		await page.locator('#editor-currency').selectOption('VES');
		await page.getByLabel('En una moneda base y convertir al generar').check();
		await page.locator('#editor-rate-currency').selectOption('USD');
		await page.locator('#editor-rate').fill('1083.6445');
		await page.locator('[data-line="0"]').fill('Servicio de consultoría mensual');
		await page.getByTestId('editor-base-price').first().fill('1250');
		const sheet = page.locator('#editor-preview .sheet');
		await expect(sheet).toBeVisible();
		await expect(sheet).toContainText('Servicio de consultoría mensual');
		const overflow = await sheet.evaluate((el) => el.scrollWidth - el.clientWidth);
		expect(overflow).toBeLessThanOrEqual(0);
		const preview = await page.locator('#editor-preview').boundingBox();
		expect(preview!.width).toBeGreaterThanOrEqual(440);
	});

	test(`at ${width} a base-currency item line keeps its amount and remove button on one row inside the card`, async ({ page }) => {
		await page.setViewportSize({ width, height: 900 });
		await mockApi(page);
		await page.goto('/editor');
		await page.locator('#editor-currency').selectOption('VES');
		await page.getByLabel('En una moneda base y convertir al generar').check();
		await page.locator('#editor-rate-currency').selectOption('USD');
		await page.locator('#editor-rate').fill('1083.6445');
		const line = page.locator('.lines .line:not(.head)').first();
		await line.locator('[data-line="0"]').fill('Servicio');
		await line.getByTestId('editor-base-price').fill('1250');
		const description = (await line.locator('[data-line="0"]').boundingBox())!;
		const remove = (await line.getByRole('button', { name: 'Quitar línea' }).boundingBox())!;
		expect(Math.abs(remove.y + remove.height / 2 - (description.y + description.height / 2))).toBeLessThan(12);
		const card = (await line.locator('xpath=ancestor::section[1]').boundingBox())!;
		const amount = (await line.getByTestId('editor-line-amount').boundingBox())!;
		const approx = (await line.getByTestId('editor-line-approx').boundingBox())!;
		expect(amount.x + amount.width).toBeLessThanOrEqual(card.x + card.width);
		expect(approx.x + approx.width).toBeLessThanOrEqual(card.x + card.width);
	});
}

for (const width of [1280, 1920]) {
	test(`at ${width} the editor preview keeps the detail sheet format, scaled to fit`, async ({ page }) => {
		await page.setViewportSize({ width, height: 900 });
		await mockApi(page);
		await page.goto('/editor');
		const sheet = page.locator('#editor-preview .sheet');
		await expect(sheet).toBeVisible();
		// Same layout as the invoice detail: the 620 px design sheet, two header and two party columns, one-line title.
		const layout = await sheet.evaluate((el) => {
			const columns = el.querySelectorAll('.columns');
			const title = el.querySelector('h1, .title, .doc-title') as HTMLElement | null;
			const dl = el.querySelector('dl') as HTMLElement | null;
			return {
				width: el.offsetWidth,
				columns: [...columns].map((c) => getComputedStyle(c).gridTemplateColumns.split(' ').length),
				titleLines: title ? Math.round(title.getBoundingClientRect().height / parseFloat(getComputedStyle(title).lineHeight || '1')) : null,
				dlColumns: dl ? getComputedStyle(dl).gridTemplateColumns.split(' ').length : null
			};
		});
		expect(layout.width).toBe(620);
		for (const count of layout.columns) expect(count).toBe(2);
		expect(layout.dlColumns).toBe(2);
		const preview = (await page.locator('#editor-preview').boundingBox())!;
		const shown = (await sheet.boundingBox())!;
		expect(shown.x + shown.width).toBeLessThanOrEqual(preview.x + preview.width);
	});
}

test('at 1600 a base-mode item line keeps description, quantity and price inputs on one row', async ({ page }) => {
	await page.setViewportSize({ width: 1600, height: 900 });
	await mockApi(page);
	await page.goto('/editor');
	await page.getByLabel('En una moneda base y convertir al generar').check();
	await page.locator('#editor-rate').fill('40');
	const line = page.locator('.lines .line:not(.head)').first();
	await line.locator('[data-line="0"]').fill('a');
	await line.getByTestId('editor-base-price').fill('100');
	await expect(line.getByTestId('editor-converted-price')).toBeVisible();
	const tops = await Promise.all(
		[line.locator('[data-line="0"]'), line.getByLabel('Cant.'), line.getByTestId('editor-base-price')].map(async (input) => (await input.boundingBox())!.y)
	);
	expect(Math.max(...tops) - Math.min(...tops)).toBeLessThanOrEqual(1);
});

test('at 360 a base-mode item line keeps the quantity and price inputs level', async ({ page }) => {
	await page.setViewportSize({ width: 360, height: 800 });
	await mockApi(page);
	await page.goto('/editor');
	await page.getByLabel('En una moneda base y convertir al generar').check();
	await page.locator('#editor-rate').fill('40');
	const line = page.locator('.lines .line:not(.head)').first();
	await line.getByTestId('editor-base-price').fill('10000');
	await expect(line.getByTestId('editor-converted-price')).toBeVisible();
	const quantity = (await line.getByLabel('Cant.').boundingBox())!;
	const price = (await line.getByTestId('editor-base-price').boundingBox())!;
	expect(Math.abs(quantity.y - price.y)).toBeLessThanOrEqual(1);
});
