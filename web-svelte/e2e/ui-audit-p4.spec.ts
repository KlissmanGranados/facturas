import { expect, test, type Page } from '@playwright/test';
import { mockApi, mockSignedOut } from './fixtures/session';

const phone = (page: Page) => (page.viewportSize()?.width ?? 0) < 640;
const desktop = (page: Page) => (page.viewportSize()?.width ?? 0) >= 1280;

test.describe('S25 catalog phone cards keep every field', () => {
	test.beforeEach(async ({ page }) => {
		await mockApi(page);
	});

	test('withholdings card shows Base, Sustraendo, Por defecto and Usada en', async ({ page }) => {
		test.skip(!phone(page), 'phone cards');
		await page.goto('/withholdings');
		const card = page.locator('ul.cards > li').nth(1);
		await expect(card).toBeVisible();
		for (const label of ['Base', 'Sustraendo', 'Por defecto', 'Usada en']) await expect(card.getByText(label, { exact: true })).toBeVisible();
	});

	test('taxes card shows Por defecto and Usado en', async ({ page }) => {
		test.skip(!phone(page), 'phone cards');
		await page.goto('/taxes');
		const card = page.locator('ul.cards > li').first();
		for (const label of ['Por defecto', 'Usado en']) await expect(card.getByText(label, { exact: true })).toBeVisible();
	});

	test('tax unit cards show Gaceta and Origen', async ({ page }) => {
		test.skip(!phone(page), 'phone cards');
		await page.goto('/tax-units');
		const card = page.locator('ul.cards > li').first();
		for (const label of ['Gaceta', 'Origen']) await expect(card.getByText(label, { exact: true })).toBeVisible();
	});
});

test.describe('S26 catalog toggle and alignment', () => {
	test.beforeEach(async ({ page }) => {
		await mockApi(page);
	});

	for (const path of ['/taxes', '/withholdings']) {
		test(`${path}: deactivate is a text action kept apart from delete`, async ({ page }) => {
			await page.goto(path);
			const scope = phone(page) ? page.locator('ul.cards > li').first() : page.locator('tbody tr').first();
			const toggle = scope.getByRole('button', { name: /^Desactivar/ });
			await expect(toggle).toBeVisible();
			await expect(toggle).toContainText('Desactivar');
			const remove = scope.getByRole('button', { name: /^Eliminar/ });
			const a = (await toggle.boundingBox())!;
			const b = (await remove.boundingBox())!;
			expect(b.x - (a.x + a.width) >= 12 || Math.abs(a.y - b.y) > a.height / 2).toBe(true);
		});
	}

	test('«Por defecto» says Sí or No instead of a dash', async ({ page }) => {
		await page.goto('/withholdings');
		const scope = phone(page) ? page.locator('ul.cards > li') : page.locator('tbody tr');
		await expect(scope.nth(0)).toContainText('Sí');
		await expect(scope.nth(1).getByText('No', { exact: true })).toBeVisible();
	});

	test('withholdings desktop: Sustraendo and Por defecto columns keep clear of each other', async ({ page }) => {
		test.skip(phone(page), 'table');
		await page.goto('/withholdings');
		const row = page.locator('tbody tr').nth(1);
		const gap = await row.evaluate((tr) => {
			const rect = (td: Element) => {
				const range = document.createRange();
				range.selectNodeContents(td);
				return range.getBoundingClientRect();
			};
			const heads = [...tr.closest('table')!.querySelectorAll('thead th')].map((th) => th.textContent?.trim());
			const cells = [...tr.querySelectorAll('td')];
			const sub = rect(cells[heads.indexOf('Sustraendo')]);
			const def = rect(cells[heads.indexOf('Por defecto')]);
			return def.left - sub.right;
		});
		expect(gap).toBeGreaterThanOrEqual(16);
	});
});

test.describe('S27 navigation grouping', () => {
	test.beforeEach(async ({ page }) => {
		await mockApi(page);
	});

	test('desktop: Clientes is not under a «Catálogos» group', async ({ page }) => {
		test.skip(!desktop(page), 'desktop header');
		await page.goto('/');
		const header = page.locator('header.nav-desktop');
		await expect(header.getByRole('button', { name: 'Catálogos' })).toHaveCount(0);
		await header.getByRole('button', { name: 'Datos', exact: true }).click();
		await expect(page.getByRole('menuitem', { name: 'Clientes' })).toBeVisible();
	});

	test('phone sheet: Clientes is not under «Catálogos» and Exportaciones sits under a group heading', async ({ page }) => {
		test.skip(!phone(page), 'phone sheet');
		await page.goto('/');
		await page.locator('nav.bottom-nav').getByRole('button', { name: 'Más' }).click();
		const sheet = page.getByRole('dialog', { name: 'Más opciones' });
		await expect(sheet.getByRole('heading', { name: 'Catálogos' })).toHaveCount(0);
		const clients = sheet.locator('section', { has: page.getByRole('link', { name: 'Clientes' }) });
		await expect(clients.getByRole('heading', { level: 3 })).toHaveText('Datos');
		const exports = sheet.locator('section', { has: page.getByRole('link', { name: 'Exportaciones' }) });
		await expect(exports.getByRole('heading', { level: 3 })).toHaveCount(1);
	});
});

test.describe('S28 clients', () => {
	test.beforeEach(async ({ page }) => {
		await mockApi(page);
	});

	test('Escape with typed data asks «¿Descartar cambios?»; keeping the form open works', async ({ page }) => {
		await page.goto('/clients');
		await page.getByRole('button', { name: 'Nuevo cliente' }).click();
		const form = page.getByRole('dialog', { name: 'Nuevo cliente' });
		await form.getByLabel('Nombre').fill('Cliente de prueba');
		await page.keyboard.press('Escape');
		const confirm = page.getByRole('alertdialog', { name: '¿Descartar cambios?' });
		await expect(confirm).toBeVisible();
		await confirm.getByRole('button', { name: 'Seguir editando' }).click();
		await expect(form).toBeVisible();
		await expect(form.getByLabel('Nombre')).toHaveValue('Cliente de prueba');
		await page.keyboard.press('Escape');
		await page.getByRole('alertdialog').getByRole('button', { name: 'Descartar cambios' }).click();
		await expect(form).toHaveCount(0);
	});

	test('Escape on an untouched form closes it without asking', async ({ page }) => {
		await page.goto('/clients');
		await page.getByRole('button', { name: 'Nuevo cliente' }).click();
		await page.keyboard.press('Escape');
		await expect(page.getByRole('dialog')).toHaveCount(0);
		await expect(page.getByRole('alertdialog')).toHaveCount(0);
	});

	test('fields carry type and autocomplete', async ({ page }) => {
		await page.goto('/clients');
		await page.getByRole('button', { name: 'Nuevo cliente' }).click();
		const form = page.getByRole('dialog', { name: 'Nuevo cliente' });
		await expect(form.getByLabel('Email', { exact: true })).toHaveAttribute('type', 'email');
		await expect(form.getByLabel('Teléfono')).toHaveAttribute('type', 'tel');
		for (const label of ['Nombre', 'Número de documento', 'Email', 'Teléfono', 'Dirección', 'Ciudad']) {
			await expect(form.getByLabel(label, { exact: false }).first()).toHaveAttribute('autocomplete', /.+/);
		}
	});

	test('«Eliminar cliente» looks disabled and states its reason', async ({ page }) => {
		await page.goto('/clients');
		const scope = phone(page) ? page.locator('ul.cards > li').first() : page.locator('tbody tr').first();
		await scope.getByRole('button', { name: 'Más acciones' }).click();
		const item = page.getByRole('menuitem', { name: /Eliminar cliente/ });
		await expect(item).toBeDisabled();
		const style = await item.evaluate((node) => ({ opacity: Number(getComputedStyle(node).opacity), cursor: getComputedStyle(node).cursor }));
		expect(style.opacity).toBeLessThan(1);
		expect(style.cursor).toBe('not-allowed');
		await expect(item.getByText('No se puede eliminar: el cliente tiene notas registradas')).toBeVisible();
	});

	test('the search announces its result count in a status region', async ({ page }) => {
		await page.goto('/clients');
		await page.getByLabel('Buscar').fill('zzzz-sin-resultados');
		await expect(page.getByRole('status').filter({ hasText: '0 resultado(s)' })).toHaveCount(1);
		await page.getByLabel('Buscar').fill('');
		await expect(page.getByRole('status').filter({ hasText: /^\d+ resultado\(s\)$/ })).toHaveCount(1);
	});

	test('phone search placeholder is short', async ({ page }) => {
		test.skip(!phone(page), 'phone');
		await page.goto('/clients');
		const placeholder = await page.getByLabel('Buscar').getAttribute('placeholder');
		expect((placeholder ?? '').length).toBeLessThanOrEqual(20);
	});
});

test.describe('S29 banks', () => {
	test.beforeEach(async ({ page }) => {
		await mockApi(page);
	});

	test('bank code only shows for «Otro código»; currency is a select', async ({ page }) => {
		await page.goto('/banks');
		await page.getByRole('button', { name: 'Nueva cuenta bancaria' }).click();
		const form = page.getByRole('dialog', { name: 'Nueva cuenta bancaria' });
		const code = form.getByLabel(/Código del banco/);
		await expect(code).toHaveCount(0);
		await form.getByLabel('Banco', { exact: true }).selectOption('other');
		await expect(code).toBeVisible();
		await form.getByLabel('Banco', { exact: true }).selectOption('0134');
		await expect(code).toHaveCount(0);
		expect(await form.getByLabel('Moneda').evaluate((node) => node.tagName)).toBe('SELECT');
	});

	test('a saved credential is not marked required and the idle save explains itself', async ({ page }) => {
		await page.goto('/banks');
		const row = phone(page) ? page.locator('ul.cards > li').first() : page.locator('tbody tr').first();
		await row.getByRole('button', { name: /Automatización/ }).click();
		const dialog = page.getByRole('dialog', { name: /Automatización/ });
		await expect(dialog.locator('#bank-sync-password')).toBeVisible();
		await expect(dialog.locator('label[for="bank-sync-password"] .required')).toHaveCount(0);
		const save = dialog.getByRole('button', { name: 'Guardar automatización' });
		await expect(save).toBeDisabled();
		await expect(dialog.getByText('No hay cambios por guardar')).toBeVisible();
		await expect(save).toHaveAttribute('aria-describedby', /.+/);
	});

	test('«Cuenta seleccionada» is not shown next to a filter that says «Todas»', async ({ page }) => {
		await page.goto('/banks?tab=movements');
		await expect(page.getByRole('tab', { name: 'Movimientos' })).toHaveAttribute('aria-selected', 'true');
		await expect(page.getByText(/Cuenta seleccionada/)).toHaveCount(0);
		await page.getByRole('tab', { name: 'Importaciones' }).click();
		await expect(page.getByText(/Cuenta seleccionada/)).toBeVisible();
	});

	test('the active tab sits inside the visible strip', async ({ page }) => {
		test.skip(!phone(page), 'phone');
		await page.goto('/banks?tab=movements');
		const strip = page.getByRole('tablist', { name: 'Secciones de bancos' });
		const tab = page.getByRole('tab', { name: 'Movimientos' });
		await expect(tab).toHaveAttribute('aria-selected', 'true');
		await expect
			.poll(async () => {
				const a = (await strip.boundingBox())!;
				const b = (await tab.boundingBox())!;
				return b.x >= a.x - 1 && b.x + b.width <= a.x + a.width + 1;
			})
			.toBe(true);
	});

	test('phone account cards show the masked number and keep «⋯» on the action row', async ({ page }) => {
		test.skip(!phone(page), 'phone cards');
		await page.goto('/banks');
		const card = page.locator('ul.cards > li').first();
		await expect(card.getByText('•••• 4508')).toBeVisible();
		const edit = (await card.getByRole('button', { name: 'Editar' }).boundingBox())!;
		const more = (await card.getByRole('button', { name: 'Más acciones' }).boundingBox())!;
		expect(Math.abs(edit.y - more.y)).toBeLessThan(6);
	});
});

test.describe('S30 settings', () => {
	test.beforeEach(async ({ page }) => {
		await mockApi(page);
	});

	test('scrolled to the bottom the index marks «Divisa»', async ({ page }) => {
		await page.goto('/settings');
		await expect(page.getByRole('heading', { name: 'Divisa', level: 2 })).toBeVisible();
		await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight));
		await expect(page.locator('nav.index a[aria-current="true"]')).toHaveText('Divisa');
	});

	test('sections saved with the bar share one wording; appearance says it is instant', async ({ page }) => {
		await page.goto('/settings');
		await expect(page.getByText('Se aplica al pulsar «Guardar cambios».', { exact: true })).toHaveCount(3);
		await expect(page.getByText('Se aplica al guardar.', { exact: false })).toHaveCount(0);
		await expect(page.getByText('El tema se aplica y guarda al instante', { exact: false })).toBeVisible();
	});
});

test.describe('S31 login and sharing', () => {
	test('the password toggle switches the input type', async ({ page }) => {
		await mockSignedOut(page);
		await page.goto('/login');
		const input = page.getByLabel(/^Contraseña/);
		const toggle = page.getByRole('button', { name: 'Mostrar contraseña' });
		await expect(toggle).toHaveAttribute('aria-pressed', 'false');
		await expect(input).toHaveAttribute('type', 'password');
		await toggle.click();
		await expect(input).toHaveAttribute('type', 'text');
		await expect(page.getByRole('button', { name: 'Ocultar contraseña' })).toHaveAttribute('aria-pressed', 'true');
	});

	test('an empty submit is enabled, shows field errors and sends nothing', async ({ page }) => {
		await mockSignedOut(page);
		const sent: string[] = [];
		page.on('request', (request) => {
			if (request.url().includes('/auth/login') && !request.url().includes('/passkey')) sent.push(request.url());
		});
		await page.goto('/login');
		const submit = page.getByRole('button', { name: 'Iniciar sesión' });
		await expect(submit).toBeEnabled();
		await submit.click();
		await expect(page.getByLabel('Usuario')).toHaveAttribute('aria-invalid', 'true');
		await expect(page.getByLabel(/^Contraseña/)).toHaveAttribute('aria-invalid', 'true');
		await expect(page.getByText('Este campo es obligatorio.')).toHaveCount(2);
		await expect(page.getByLabel('Usuario')).toBeFocused();
		expect(sent).toEqual([]);
	});

	test('the login card is vertically centred on desktop', async ({ page }) => {
		test.skip(!desktop(page), 'desktop');
		await mockSignedOut(page);
		await page.goto('/login');
		const card = (await page.locator('form.card').boundingBox())!;
		const centre = card.y + card.height / 2;
		expect(Math.abs(centre - 400)).toBeLessThan(40);
	});

	test('«Dar acceso de lectura» is enabled on an empty form', async ({ page }) => {
		await mockApi(page);
		await page.goto('/sharing');
		await expect(page.getByRole('button', { name: 'Dar acceso de lectura' })).toBeEnabled();
	});
});
