import { expect, test, type Page } from '@playwright/test';
import { mockApi, openFirstClientRecurring } from './fixtures/session';

const phone = (page: Page) => (page.viewportSize()?.width ?? 0) < 640;
const desktop = (page: Page) => (page.viewportSize()?.width ?? 0) >= 1210;

function trackPosts(page: Page): string[] {
	const posts: string[] = [];
	page.on('request', (request) => {
		if (request.method() === 'POST' && new URL(request.url()).pathname.includes('/invoices')) posts.push(request.url());
	});
	return posts;
}

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

test.describe('S11 the edited note has its own URL', () => {
	test('a note loads from /editor?id= on a fresh page load and after a reload', async ({ page }) => {
		await page.goto('/editor?id=1');
		await expect(page.getByRole('heading', { level: 1 })).toHaveText('Nota de cobro F-000001');
		await expect(page.getByLabel('Descripción').first()).toHaveValue(/consultoría/);
		await page.reload();
		await expect(page.getByRole('heading', { level: 1 })).toHaveText('Nota de cobro F-000001');
		await expect(page.getByLabel('Descripción').first()).toHaveValue(/consultoría/);
	});

	test('editing from the list puts the id in the address and survives a reload', async ({ page }) => {
		test.skip(!desktop(page), 'row menu on desktop tables');
		await page.goto('/invoices');
		const row = page.locator('tbody tr', { hasText: /(?<!N)F-000001/ }).first();
		await row.getByRole('button', { name: 'Más acciones' }).click();
		await page.getByRole('menuitem', { name: /Editar/ }).click();
		await expect(page).toHaveURL(/\/editor\?id=1$/);
		await page.reload();
		await expect(page.getByRole('heading', { level: 1 })).toHaveText('Nota de cobro F-000001');
	});

	test('a payment note keeps its kind from the id', async ({ page }) => {
		await page.goto('/editor?id=5');
		await expect(page.getByRole('heading', { level: 1 })).toContainText('Nota de pago');
	});

	test('an unknown id shows a friendly error, not a blank new note', async ({ page }) => {
		await page.goto('/editor?id=999');
		await expect(page.getByRole('alert').filter({ hasText: 'No se pudo abrir la nota' })).toBeVisible();
		await expect(page.getByRole('heading', { name: 'Nueva nota de cobro' })).toHaveCount(0);
		await page.getByRole('link', { name: 'Volver a las notas' }).click();
		await expect(page).toHaveURL(/\/invoices$/);
	});

	test('a new note keeps /editor without an id and the direction param still works', async ({ page }) => {
		await page.goto('/editor');
		await expect(page.getByRole('heading', { level: 1 })).toHaveText('Nueva nota de cobro');
		expect(page.url()).not.toContain('id=');
		await page.goto('/editor?direction=received');
		await expect(page.getByRole('heading', { level: 1 })).toHaveText('Nueva nota de pago');
	});
});

test.describe('S12 the unit price is not truncated', () => {
	test('a large price fits its input', async ({ page }) => {
		await page.goto('/editor');
		const price = page.getByLabel('Precio unit.').first();
		// Phones must fit seven digits with decimals; wider screens the largest accepted price.
		const [typed, shown] = phone(page) ? ['1234567,89', '1.234.567,89'] : ['999999999999,99', '999.999.999.999,99'];
		await price.fill(typed);
		await price.blur();
		await expect(price).toHaveValue(shown);
		const fits = await price.evaluate((node: HTMLInputElement) => node.scrollWidth <= node.clientWidth);
		expect(fits).toBe(true);
	});
});

test.describe('S13 invalid numbers show a message', () => {
	for (const [typed, message] of [
		['abc', 'Escribe un número válido'],
		['-3', 'no puede ser negativo']
	] as const) {
		test(`price "${typed}" is flagged, kept as typed and blocks the save`, async ({ page }) => {
			const posts = trackPosts(page);
			await page.goto('/editor');
			await page.getByLabel('Descripción').first().fill('Servicio');
			const price = page.getByLabel('Precio unit.').first();
			await price.fill(typed);
			await price.blur();
			await expect(price).toHaveAttribute('aria-invalid', 'true');
			await expect(price).toHaveValue(typed);
			const described = await price.getAttribute('aria-describedby');
			await expect(page.locator(`[id="${described}"]`)).toContainText(message);
			await page.getByRole('button', { name: /Guardar/ }).first().click();
			await page.waitForTimeout(300);
			expect(posts).toHaveLength(0);
			await price.fill('10');
			await expect(price).not.toHaveAttribute('aria-invalid', 'true');
		});
	}

	test('quantity must be greater than zero', async ({ page }) => {
		await page.goto('/editor');
		const quantity = page.getByLabel('Cant.').first();
		await quantity.fill('0');
		await quantity.blur();
		await expect(quantity).toHaveAttribute('aria-invalid', 'true');
		const described = await quantity.getAttribute('aria-describedby');
		await expect(page.locator(`[id="${described}"]`)).toContainText('mayor que cero');
		await quantity.fill('2');
		await expect(quantity).not.toHaveAttribute('aria-invalid', 'true');
	});
});

test.describe('S14 base currency defaults to a different one', () => {
	test('switching to base mode does not show the same-currency error and links the selects', async ({ page }) => {
		await page.goto('/editor');
		await page.getByLabel('En una moneda base y convertir al generar').check();
		await expect(page.getByTestId('editor-base-same')).toHaveCount(0);
		await expect(page.locator('#editor-rate-currency')).not.toHaveValue('VES');
		await page.locator('#editor-rate-currency').selectOption('VES');
		const alert = page.getByTestId('editor-base-same');
		await expect(alert).toBeVisible();
		const id = await alert.getAttribute('id');
		expect(id).toBeTruthy();
		for (const select of ['#editor-currency', '#editor-rate-currency']) {
			await expect(page.locator(select)).toHaveAttribute('aria-invalid', 'true');
			await expect(page.locator(select)).toHaveAttribute('aria-describedby', id!);
		}
	});
});

test.describe('S15 client picker is an ARIA combobox', () => {
	test('arrows move the active option, Enter selects, Escape closes; labelled by the card heading', async ({ page }) => {
		await page.goto('/editor');
		const trigger = page.locator('button[aria-haspopup="listbox"]');
		await expect(trigger).toHaveAttribute('role', 'combobox');
		await expect(trigger).toHaveAccessibleName('Cobrar a');
		await trigger.click();
		const input = page.getByRole('combobox', { name: 'Cobrar a' });
		await expect(input).toBeFocused();
		await expect(input).toHaveAttribute('aria-expanded', 'true');
		const list = await input.getAttribute('aria-controls');
		await expect(page.locator(`[id="${list}"]`)).toHaveAttribute('role', 'listbox');
		const first = await input.getAttribute('aria-activedescendant');
		expect(first).toBeTruthy();
		await input.press('ArrowDown');
		const second = await input.getAttribute('aria-activedescendant');
		expect(second).not.toBe(first);
		await expect(page.locator(`[id="${second}"]`)).toHaveAttribute('role', 'option');
		const name = (await page.locator(`[id="${second}"]`).locator('.name').textContent())!.trim();
		await input.press('ArrowUp');
		expect(await input.getAttribute('aria-activedescendant')).toBe(first);
		await input.press('ArrowDown');
		await input.press('Enter');
		await expect(page.getByRole('listbox')).toHaveCount(0);
		await expect(trigger).toContainText(name);
		await trigger.click();
		await page.keyboard.press('Escape');
		await expect(page.getByRole('listbox')).toHaveCount(0);
	});

	test('options show name and RIF on two lines and are at least 44px tall on phones', async ({ page }) => {
		await page.goto('/editor');
		await page.locator('button[aria-haspopup="listbox"]').click();
		const option = page.getByRole('option').first();
		const box = await option.boundingBox();
		if (phone(page)) expect(box!.height).toBeGreaterThanOrEqual(44);
		const lines = await option.evaluate((node) => {
			const name = node.querySelector('.name')!.getBoundingClientRect();
			const doc = node.querySelector('.doc')!.getBoundingClientRect();
			return { stacked: doc.top >= name.bottom - 1, clipped: node.scrollWidth > node.clientWidth };
		});
		expect(lines.stacked).toBe(true);
		expect(lines.clipped).toBe(false);
	});

	test('a missing client marks the combobox invalid', async ({ page }) => {
		await page.goto('/editor');
		await page.getByLabel('Descripción').first().fill('Servicio');
		await page.getByRole('button', { name: /Guardar/ }).first().click();
		await expect(page.locator('button[aria-haspopup="listbox"]')).toHaveAttribute('aria-invalid', 'true');
	});
});

test.describe('S16 discard dialog', () => {
	test('the keep button reads «Seguir editando»', async ({ page }) => {
		await page.goto('/editor');
		await page.getByLabel('Descripción').first().fill('Servicio');
		await page.getByRole('button', { name: 'Cancelar' }).first().click();
		const dialog = page.getByRole('alertdialog');
		await expect(dialog.getByRole('button', { name: 'Seguir editando' })).toBeVisible();
		await expect(dialog.getByRole('button', { name: 'Cancelar' })).toHaveCount(0);
		await dialog.getByRole('button', { name: 'Seguir editando' }).click();
		await expect(dialog).toHaveCount(0);
		await expect(page.getByLabel('Descripción').first()).toHaveValue('Servicio');
	});

	test('other confirm dialogs keep «Cancelar»', async ({ page }) => {
		test.skip(!desktop(page), 'row menu on desktop tables');
		await page.goto('/invoices');
		const row = page.locator('tbody tr', { hasText: /(?<!N)F-000001/ }).first();
		await row.getByRole('button', { name: 'Más acciones' }).click();
		await page.getByRole('menuitem', { name: /Eliminar/ }).click();
		const dialog = page.getByRole('alertdialog');
		await expect(dialog.getByRole('button', { name: 'Cancelar' })).toBeVisible();
	});
});

test.describe('S17 payment note', () => {
	test('the picker placeholder names the supplier', async ({ page }) => {
		await page.goto('/editor?direction=received');
		await expect(page.locator('button[aria-haspopup="listbox"]')).toHaveText('Selecciona un proveedor…');
	});

	test('the supplier reference input lines up with the number input', async ({ page }) => {
		await page.goto('/editor?direction=received');
		const number = await page.locator('#editor-number').boundingBox();
		const reference = await page.locator('#editor-supplier-ref').boundingBox();
		expect(Math.abs(number!.y - reference!.y)).toBeLessThanOrEqual(1);
	});
});

test.describe('S18 editor polish', () => {
	test('the expand preview button uses the expand icon and the modal is min(1000px, 90vw) wide', async ({ page }, info) => {
		test.skip(info.project.name !== '1280', 'one desktop run is enough');
		await page.setViewportSize({ width: 1240, height: 800 });
		await page.goto('/editor');
		const button = page.getByRole('button', { name: 'Ampliar vista previa' });
		await expect(button).toBeVisible();
		await expect(button.locator('svg path[d="M15 3h6v6"]')).toHaveCount(1);
		await button.click();
		const width = await page.getByRole('dialog').evaluate((node) => node.getBoundingClientRect().width);
		expect(Math.abs(width - Math.min(1000, 1240 * 0.9))).toBeLessThanOrEqual(2);
	});

	test('the currency prefix of a base-currency price is centered on the input', async ({ page }) => {
		await page.goto('/editor');
		await page.getByLabel('En una moneda base y convertir al generar').check();
		const price = page.getByTestId('editor-base-price').first();
		await price.fill('10');
		await price.blur();
		await expect(page.getByTestId('editor-converted-price').first()).toBeVisible();
		const input = (await price.boundingBox())!;
		const symbol = (await page.locator('.price .symbol').first().boundingBox())!;
		const symbolCenter = symbol.y + symbol.height / 2;
		expect(Math.abs(symbolCenter - (input.y + input.height / 2))).toBeLessThanOrEqual(2);
	});

	test('a disabled withholding links its reason with aria-describedby', async ({ page }) => {
		await page.route('**/api/v1/accounts/*/withholdings*', (route) =>
			route.fulfill({ json: [{ id: 9, name: 'Retención sobre IVA', rate: 100, base: 'tax', base_tax_id: 1, subtrahend: null, is_default: false, active: true }] })
		);
		await page.goto('/editor');
		for (const name of ['Impuestos', 'Retenciones']) {
			await expect(page.getByRole('heading', { name, exact: true })).toBeVisible();
			const toggle = page.getByRole('button', { name, exact: true });
			if ((await toggle.count()) > 0 && (await toggle.getAttribute('aria-expanded')) === 'false') await toggle.click();
		}
		await page.getByRole('checkbox', { name: /IVA General/ }).first().uncheck();
		const reason = page.getByTestId('withholding-needs-tax').first();
		await expect(reason).toBeVisible();
		const id = await reason.getAttribute('id');
		expect(id).toBeTruthy();
		const box = page.locator(`input[aria-describedby~="${id}"]`);
		await expect(box).toBeDisabled();
		await expect(box).toHaveCount(1);
	});

	test('the item description asks for a "next" enter key', async ({ page }) => {
		await page.goto('/editor');
		await expect(page.getByLabel('Descripción').first()).toHaveAttribute('enterkeyhint', 'next');
	});
});

test('S13 the recurring template form does not save while a number is invalid', async ({ page }) => {
	const writes: string[] = [];
	page.on('request', (request) => {
		if (['POST', 'PUT'].includes(request.method()) && request.url().includes('/recurring')) writes.push(request.method());
	});
	await page.goto('/clients');
	await openFirstClientRecurring(page);
	await page.getByTestId('recurring-new').click();
	const dialog = page.getByRole('dialog');
	await dialog.getByLabel('Nombre de la plantilla').fill('Mensual');
	await dialog.getByLabel('Descripción').first().fill('Servicio');
	const price = dialog.getByLabel('Precio unit.').first();
	await price.fill('abc');
	await price.blur();
	await expect(price).toHaveAttribute('aria-invalid', 'true');
	await dialog.locator('button[type="submit"]').click();
	await page.waitForTimeout(300);
	expect(writes).toHaveLength(0);
	await expect(price).toHaveAttribute('aria-invalid', 'true');
	await expect(price).toBeFocused();
	await expect(dialog.getByText('Escribe un número válido')).toBeVisible();
});
