import { expect, test, type Locator, type Page } from '@playwright/test';
import { mockApi, openFirstClientRecurring } from './fixtures/session';

/*
 * Overlays: the system Back button, the scroll lock, the focus of the «Más» sheet, the discard question of
 * the form dialogs and a confirmation that shows over what is open. The stack itself is unit-tested in
 * src/lib/ui/overlay.test.ts; this is what only a browser can show.
 */

const phone = (page: Page) => (page.viewportSize()?.width ?? 0) < 900;

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

/** Starts on /clients so that «the previous page» of /invoices is known. */
async function startAtInvoices(page: Page) {
	await page.goto('/clients');
	await expect(page.getByRole('heading', { name: 'Clientes' }).first()).toBeVisible();
	await page.goto('/invoices');
	await expect(page.getByText('F-000001', { exact: true }).first()).toBeVisible();
}

async function openDetail(page: Page) {
	await page.getByText('F-000001', { exact: true }).first().click();
	await expect(page.getByRole('dialog')).toBeVisible();
}

const askDelete = (page: Page) => page.getByRole('dialog').getByRole('button', { name: 'Eliminar nota' }).click();

test.describe('the Back button', () => {
	test('closes the overlay on top only, and a second Back closes the next', async ({ page }) => {
		await startAtInvoices(page);
		await openDetail(page);
		await askDelete(page);
		await expect(page.getByRole('alertdialog')).toBeVisible();

		await page.goBack();
		await expect(page.getByRole('alertdialog')).toHaveCount(0);
		await expect(page.getByRole('dialog')).toBeVisible();
		await expect(page).toHaveURL(/\/invoices$/);

		await page.goBack();
		await expect(page.getByRole('dialog')).toHaveCount(0);
		await expect(page).toHaveURL(/\/invoices$/);

		// Nothing of the overlays is left in the history: the next Back is the real previous page.
		await page.goBack();
		await expect(page).toHaveURL(/\/clients$/);
	});

	test('closing with the close button, Escape or code leaves the history as it was', async ({ page }) => {
		await startAtInvoices(page);

		await openDetail(page);
		await page.getByRole('dialog').getByRole('button', { name: 'Cerrar' }).click();
		await expect(page.getByRole('dialog')).toHaveCount(0);

		await openDetail(page);
		await page.keyboard.press('Escape');
		await expect(page.getByRole('dialog')).toHaveCount(0);

		// Closed by code: the confirmation closes itself when its work ends.
		await openDetail(page);
		await askDelete(page);
		await page.getByRole('alertdialog').getByRole('button', { name: 'Cancelar' }).click();
		await expect(page.getByRole('alertdialog')).toHaveCount(0);
		await page.keyboard.press('Escape');
		await expect(page.getByRole('dialog')).toHaveCount(0);

		// Whatever the opens added is gone again: one Back is the page before.
		await page.goBack();
		await expect(page).toHaveURL(/\/clients$/);
	});

	test('a navigation closes the overlay instead of carrying it along, and leaves one entry', async ({ page }) => {
		await startAtInvoices(page);
		await openDetail(page);
		// «Editar» opens the editor: a real navigation while the modal is open.
		await page.getByRole('dialog').getByRole('button', { name: 'Editar' }).click();
		await expect(page).toHaveURL(/\/editor/);
		await expect(page.getByRole('dialog')).toHaveCount(0);

		await page.goBack();
		await expect(page).toHaveURL(/\/invoices$/);
		await expect(page.getByRole('dialog')).toHaveCount(0);
		await page.goBack();
		await expect(page).toHaveURL(/\/clients$/);
	});

	test('a link in the «Más» sheet navigates and the next Back is the page it left', async ({ page }) => {
		test.skip(!phone(page), 'the «Más» sheet is a phone control');
		await startAtInvoices(page);
		await page.getByRole('button', { name: 'Más', exact: true }).click();
		const sheet = page.getByRole('dialog');
		await expect(sheet).toBeVisible();
		await sheet.getByRole('link', { name: 'Impuestos' }).click();
		await expect(page).toHaveURL(/\/taxes$/);
		await expect(page.getByRole('dialog')).toHaveCount(0);
		await page.goBack();
		await expect(page).toHaveURL(/\/invoices$/);
	});

	test('Back closes the «Más» sheet', async ({ page }) => {
		test.skip(!phone(page), 'the «Más» sheet is a phone control');
		await startAtInvoices(page);
		await page.getByRole('button', { name: 'Más', exact: true }).click();
		await expect(page.getByRole('dialog')).toBeVisible();
		await page.goBack();
		await expect(page.getByRole('dialog')).toHaveCount(0);
		await expect(page).toHaveURL(/\/invoices$/);
	});

	test('does not close a confirmation while its work runs, and the work is not lost', async ({ page }) => {
		let release!: () => void;
		const gate = new Promise<void>((resolve) => (release = resolve));
		let deletes = 0;
		await page.route('**/api/v1/accounts/*/invoices/*', async (route) => {
			if (route.request().method() !== 'DELETE') return route.fallback();
			deletes++;
			await gate;
			return route.fulfill({ status: 204, body: '' });
		});
		await startAtInvoices(page);
		await openDetail(page);
		await askDelete(page);
		const confirm = page.getByRole('alertdialog');
		await confirm.getByTestId('confirm-required-text').fill('F-000001');
		await confirm.getByRole('button', { name: 'Eliminar nota' }).click();
		await expect(confirm.getByRole('button', { name: 'Eliminar nota' })).toHaveAttribute('aria-busy', 'true');

		await page.goBack();
		await expect(confirm).toBeVisible();
		await expect(page.getByRole('dialog')).toBeVisible();
		expect(deletes).toBe(1);

		release();
		await expect(confirm).toHaveCount(0);
		expect(deletes).toBe(1);
	});

	test('a page reload with an overlay open leaves a usable history', async ({ page }) => {
		await startAtInvoices(page);
		await openDetail(page);
		await page.reload();
		await expect(page.getByText('F-000001', { exact: true }).first()).toBeVisible();
		await expect(page.getByRole('dialog')).toHaveCount(0);
		// Documented behavior: the router does not restore shallow state, so one stale entry of the same page
		// is left. The first Back seems to do nothing, the second is the real previous page.
		await page.goBack();
		await expect(page).toHaveURL(/\/invoices$/);
		await expect(page.getByRole('dialog')).toHaveCount(0);
		await page.goBack();
		await expect(page).toHaveURL(/\/clients$/);
	});

	test('repeated Back presses leave a busy confirmation and the history alone, and one Back is the previous page afterwards', async ({ page }) => {
		let release!: () => void;
		const gate = new Promise<void>((resolve) => (release = resolve));
		await page.route('**/api/v1/accounts/*/invoices/*', async (route) => {
			if (route.request().method() !== 'DELETE') return route.fallback();
			await gate;
			return route.fulfill({ status: 204, body: '' });
		});
		await startAtInvoices(page);
		await openDetail(page);
		await askDelete(page);
		const confirm = page.getByRole('alertdialog');
		await confirm.getByTestId('confirm-required-text').fill('F-000001');
		await confirm.getByRole('button', { name: 'Eliminar nota' }).click();
		await expect(confirm.getByRole('button', { name: 'Eliminar nota' })).toHaveAttribute('aria-busy', 'true');
		const length = await page.evaluate(() => history.length);

		for (let press = 0; press < 6; press++) {
			await page.evaluate(() => history.back());
			await page.waitForTimeout(120);
			await expect(confirm).toBeVisible();
			await expect(page.getByRole('dialog')).toHaveCount(1);
			await expect(page).toHaveURL(/\/invoices$/);
		}
		expect(await page.evaluate(() => history.length)).toBe(length);

		release();
		await expect(confirm).toHaveCount(0);
		await expect(page.getByRole('dialog')).toHaveCount(0);
		await expect.poll(() => page.evaluate(() => document.documentElement.classList.contains('overlay-open'))).toBe(false);
		await page.goBack();
		await expect(page).toHaveURL(/\/clients$/);
	});

	test('a changed form whose save answers 401 ends on the login page with no dialog and no scroll lock', async ({ page }) => {
		await page.route('**/api/v1/accounts/*/taxes', (route) =>
			route.request().method() === 'POST'
				? route.fulfill({ status: 401, contentType: 'application/json', body: JSON.stringify({ error: { code: 'auth.unauthorized', message: 'Sesión vencida' } }) })
				: route.fallback()
		);
		await page.goto('/taxes');
		await page.getByRole('button', { name: 'Nuevo impuesto' }).click();
		const dialog = page.getByRole('dialog', { name: /Nuevo impuesto/ });
		await dialog.getByLabel('Nombre').fill('IVA especial');
		await dialog.getByRole('button', { name: /Guardar/ }).click();
		await expect(page).toHaveURL(/\/login/);
		await expect(page.getByRole('dialog')).toHaveCount(0);
		await expect(page.getByRole('alertdialog')).toHaveCount(0);
		await expect.poll(() => page.evaluate(() => document.documentElement.classList.contains('overlay-open'))).toBe(false);
	});
});

test.describe('scroll lock', () => {
	test('the page behind does not scroll while one or two overlays are open and keeps its position', async ({ page }) => {
		await startAtInvoices(page);
		// A long page whose row is far down: opening the detail scrolls the page to it.
		await page.evaluate(() => (document.body.style.paddingTop = '1200px'));
		await openDetail(page);
		const top = await page.evaluate(() => window.scrollY);
		expect(top).toBeGreaterThan(0);
		const wheel = async () => {
			// Over the header: it does not scroll, so only the lock keeps the page still (the body has overscroll containment too).
			await page.mouse.move(40, 20);
			await page.mouse.wheel(0, 600);
			await page.waitForTimeout(150);
		};
		await wheel();
		expect(await page.evaluate(() => window.scrollY)).toBe(top);

		await askDelete(page);
		await expect(page.getByRole('alertdialog')).toBeVisible();
		await wheel();
		expect(await page.evaluate(() => window.scrollY)).toBe(top);

		// Closing the upper one keeps the lock; closing the last one gives the page back where it was.
		await page.getByRole('alertdialog').getByRole('button', { name: 'Cancelar' }).click();
		await wheel();
		expect(await page.evaluate(() => window.scrollY)).toBe(top);
		await page.keyboard.press('Escape');
		await expect(page.getByRole('dialog')).toHaveCount(0);
		expect(await page.evaluate(() => window.scrollY)).toBe(top);
		// The lock is gone: the page scrolls again (up, because it may already be at its end).
		await page.mouse.wheel(0, -200);
		await expect.poll(() => page.evaluate(() => window.scrollY)).toBeLessThan(top);
	});
});

test.describe('the «Más» sheet', () => {
	test('traps focus and gives it back to the button that opened it', async ({ page }) => {
		test.skip(!phone(page), 'the «Más» sheet is a phone control');
		await startAtInvoices(page);
		const opener = page.getByRole('button', { name: 'Más', exact: true });
		await opener.click();
		const sheet = page.getByRole('dialog');
		await expect(sheet).toBeVisible();
		const inside = () => sheet.evaluate((node) => node.contains(document.activeElement));
		expect(await inside()).toBe(true);
		for (let index = 0; index < 40; index++) {
			await page.keyboard.press('Tab');
			expect(await inside()).toBe(true);
		}
		for (let index = 0; index < 40; index++) {
			await page.keyboard.press('Shift+Tab');
			expect(await inside()).toBe(true);
		}
		await page.keyboard.press('Escape');
		await expect(page.getByRole('dialog')).toHaveCount(0);
		await expect(opener).toBeFocused();
	});
});

/** The eight forms that must ask before they discard what was typed. */
const forms: { name: string; title: RegExp; open: (page: Page) => Promise<void> }[] = [
	{
		name: 'tax',
		title: /Nuevo impuesto/,
		open: async (page) => {
			await page.goto('/taxes');
			await page.getByRole('button', { name: 'Nuevo impuesto' }).click();
		}
	},
	{
		name: 'withholding',
		title: /Nueva retención/,
		open: async (page) => {
			await page.goto('/withholdings');
			await page.getByRole('button', { name: 'Nueva retención' }).click();
		}
	},
	{
		name: 'recurring',
		title: /Nueva plantilla automática/,
		open: async (page) => {
			await page.goto('/clients');
			await openFirstClientRecurring(page);
			await page.getByTestId('recurring-new').click();
		}
	},
	{
		name: 'mail sender',
		title: /Nuevo remitente/,
		open: async (page) => {
			await page.goto('/settings');
			await page.getByTestId('mail-sender-add').click();
		}
	},
	{
		name: 'mail template',
		title: /^Nueva plantilla$/,
		open: async (page) => {
			await page.goto('/settings');
			await page.getByTestId('mail-template-add').click();
		}
	},
	{
		name: 'bank account',
		title: /Nueva cuenta bancaria/,
		open: async (page) => {
			await page.goto('/banks');
			await page.getByRole('button', { name: 'Nueva cuenta bancaria' }).click();
		}
	},
	{
		name: 'bank sync configuration',
		title: /Automatización/,
		open: async (page) => {
			await page.goto('/banks');
			await page.getByRole('button', { name: 'Automatización' }).first().click();
			await expect(page.getByRole('dialog').getByLabel('Usuario')).toBeVisible();
		}
	},
	{
		name: 'user password',
		title: /Asignar contraseña a/,
		open: async (page) => {
			await page.goto('/users');
			await page.getByTestId('user-set-password').first().click();
		}
	}
];

const firstField = (dialog: Locator) => dialog.locator('input:not([type=checkbox]):not([type=hidden]):not([type=number]):not([readonly]), textarea').first();

test.describe('form dialogs ask before discarding what was typed', () => {
	for (const form of forms) {
		test(`${form.name}: untouched closes at once, typed asks first`, async ({ page }) => {
			await form.open(page);
			const dialog = page.getByRole('dialog', { name: form.title });
			await expect(dialog).toBeVisible();

			// Untouched: Escape and the close button close it without a question.
			await page.keyboard.press('Escape');
			await expect(dialog).toHaveCount(0);
			await expect(page.getByRole('alertdialog')).toHaveCount(0);
			await form.open(page);
			await expect(dialog).toBeVisible();
			await dialog.getByRole('button', { name: 'Cerrar' }).first().click();
			await expect(dialog).toHaveCount(0);
			await expect(page.getByRole('alertdialog')).toHaveCount(0);

			// Typed: the question shows over the form, «Seguir editando» returns to it as it was.
			await form.open(page);
			await expect(dialog).toBeVisible();
			const field = firstField(dialog);
			await field.fill('typed here');
			await page.keyboard.press('Escape');
			const question = page.getByRole('alertdialog');
			await expect(question).toBeVisible();
			await expect(question.getByRole('heading', { name: '¿Descartar cambios?' })).toBeVisible();
			await expect(dialog).toBeVisible();
			await question.getByRole('button', { name: 'Seguir editando' }).click();
			await expect(page.getByRole('alertdialog')).toHaveCount(0);
			await expect(dialog).toBeVisible();
			await expect(field).toHaveValue('typed here');

			// The backdrop and Cancel ask too, and discarding closes the form.
			await dialog.getByRole('button', { name: /^(Cancelar|Cerrar)$/ }).last().click();
			await expect(page.getByRole('alertdialog')).toBeVisible();
			await page.getByRole('alertdialog').getByRole('button', { name: 'Descartar cambios' }).click();
			await expect(dialog).toHaveCount(0);
			await expect(page.getByRole('alertdialog')).toHaveCount(0);
		});
	}

	test('Back asks too, and «Seguir editando» keeps the form with its errors, focus and scroll', async ({ page }) => {
		await forms[2].open(page);
		const dialog = page.getByRole('dialog', { name: forms[2].title });
		await expect(dialog.getByLabel('Nombre de la plantilla')).toBeVisible();
		// An error: saving with no name.
		await dialog.getByRole('button', { name: /Guardar/ }).last().click();
		const name = dialog.getByLabel('Nombre de la plantilla');
		await name.fill('Mensual');
		await dialog.getByLabel('CC', { exact: true }).fill('mal');
		await expect(dialog.getByText('Correo no válido: mal')).toBeVisible();
		const body = dialog.locator('.body');
		await body.evaluate((node) => (node.scrollTop = 120));
		const scrolled = await body.evaluate((node) => node.scrollTop);
		await dialog.evaluate((node) => ((node as HTMLElement).dataset.mounted = 'yes'));

		await page.goBack();
		const question = page.getByRole('alertdialog');
		await expect(question).toBeVisible();
		await question.getByRole('button', { name: 'Seguir editando' }).click();
		await expect(page.getByRole('alertdialog')).toHaveCount(0);

		// The same dialog, not a new one: its marker, error, value and scroll survived.
		await expect(dialog).toHaveAttribute('data-mounted', 'yes');
		await expect(dialog.getByText('Correo no válido: mal')).toBeVisible();
		await expect(name).toHaveValue('Mensual');
		expect(await body.evaluate((node) => node.scrollTop)).toBe(scrolled);
		// The form kept its history entry: Back asks again instead of leaving the page.
		await page.goBack();
		await expect(page.getByRole('alertdialog')).toBeVisible();
	});
});

test('a confirmation over an open detail leaves the detail mounted', async ({ page }) => {
	await startAtInvoices(page);
	await openDetail(page);
	const detail = page.getByRole('dialog');
	await detail.evaluate((node) => ((node as HTMLElement).dataset.mounted = 'yes'));
	await askDelete(page);
	await expect(page.getByRole('alertdialog')).toBeVisible();
	await expect(detail).toHaveAttribute('data-mounted', 'yes');
	await page.getByRole('alertdialog').getByRole('button', { name: 'Cancelar' }).click();
	await expect(page.getByRole('alertdialog')).toHaveCount(0);
	await expect(detail).toHaveAttribute('data-mounted', 'yes');
});
