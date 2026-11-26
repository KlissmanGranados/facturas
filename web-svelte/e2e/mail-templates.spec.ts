import { expect, test, type Page } from '@playwright/test';
import * as data from './fixtures/data';
import { mockApi } from './fixtures/session';

const noOverflow = () => document.documentElement.scrollWidth <= window.innerWidth;
const json = (body: unknown, status = 200) => ({ status, contentType: 'application/json', body: JSON.stringify(body) });

/** The account has the two fixture templates (the default fixture has none). */
async function withTemplates(page: Page) {
	await mockApi(page);
	await page.route('**/api/v1/accounts/*/mail-templates', (route) => (route.request().method() === 'GET' ? route.fulfill(json(data.TEMPLATES)) : route.fallback()));
}

test('settings lists the templates with the default badge and no horizontal overflow', async ({ page }) => {
	await withTemplates(page);
	await page.goto('/settings');
	const section = page.getByTestId('mail-templates');
	await expect(section.getByTestId('mail-template-row-name')).toHaveCount(2);
	await expect(section.getByText('Predeterminada', { exact: true })).toBeVisible();
	await expect(section.getByTestId('mail-template-default')).toHaveCount(1);
	await expect(section.getByRole('button', { name: 'Agregar plantilla' })).toBeVisible();
	expect(await page.evaluate(noOverflow)).toBe(true);
});

test('deleting a template in use shows the server message', async ({ page }) => {
	await withTemplates(page);
	await page.route('**/api/v1/accounts/*/mail-templates/2', (route) =>
		route.request().method() === 'DELETE'
			? route.fulfill(json({ error: { code: 'mail_template.in_use', message: 'En uso por las plantillas: Mensual' } }, 409))
			: route.fallback()
	);
	await page.goto('/settings');
	await page.getByTestId('mail-templates').getByRole('button', { name: 'Eliminar' }).nth(1).click();
	await page.getByRole('alertdialog').getByRole('button', { name: 'Eliminar' }).click();
	await expect(page.getByText('En uso por las plantillas: Mensual')).toBeVisible();
});

test('the editor lists every variable, inserts at the cursor, previews and flags unknown names', async ({ page }) => {
	await withTemplates(page);
	await page.goto('/settings');
	await page.getByTestId('mail-template-add').click();
	const editor = page.getByTestId('mail-template-editor');

	// The panel shows each variable with its description and example value.
	const variables = editor.getByTestId('mail-template-variable');
	await expect(variables).toHaveCount(data.TEMPLATE_VARIABLES.variables.length);
	await expect(editor.getByText('Número de la factura')).toBeVisible();
	await expect(editor.getByText('Ejemplo: F-000123')).toBeVisible();

	const subject = editor.getByTestId('mail-template-subject');
	const body = editor.getByTestId('mail-template-body');
	await editor.getByTestId('mail-template-name').fill('Nueva');
	await subject.fill('Factura  ');
	await subject.focus();
	await subject.evaluate((element: HTMLInputElement) => element.setSelectionRange(8, 8));
	await variables.filter({ hasText: '{{invoice_number}}' }).click();
	await expect(subject).toHaveValue('Factura {{invoice_number}} ');
	await body.fill('Hola, ');
	await variables.filter({ hasText: '{{invoice_month}}' }).click();
	await expect(body).toHaveValue('Hola, {{invoice_month}}');

	// The live preview uses the example values.
	await expect(editor.getByTestId('mail-template-preview-subject')).toHaveText('Factura F-000123');
	await expect(editor.getByTestId('mail-template-preview-body')).toHaveText('Hola, noviembre 2026');
	await expect(page.getByRole('button', { name: 'Guardar plantilla' })).toBeEnabled();
	expect(await page.evaluate(noOverflow)).toBe(true);

	// An unknown variable is an inline error and blocks saving.
	await body.fill('Hola {{nope}}');
	await expect(editor.getByTestId('mail-template-unknown')).toContainText('{{nope}}');
	await expect(page.getByRole('button', { name: 'Guardar plantilla' })).toBeDisabled();
});

test('the variables panel stacks under the editor on phones', async ({ page, viewport }) => {
	test.skip((viewport?.width ?? 0) >= 640, 'phones only');
	await withTemplates(page);
	await page.goto('/settings');
	await page.getByTestId('mail-template-add').click();
	const form = await page.locator('#mail-template-form').boundingBox();
	const panel = await page.getByTestId('mail-template-variables').boundingBox();
	expect(panel!.y).toBeGreaterThanOrEqual(form!.y + form!.height - 1);
	expect(await page.evaluate(noOverflow)).toBe(true);
});

test('saving a new template posts name, subject and body', async ({ page }) => {
	await withTemplates(page);
	let body: unknown = null;
	await page.route('**/api/v1/accounts/*/mail-templates', (route) => {
		if (route.request().method() !== 'POST') return route.fallback();
		body = route.request().postDataJSON();
		return route.fulfill(json({ id: 9, name: 'Nueva', subject: 'Hola {{client_name}}', body: '', is_default: false }, 201));
	});
	await page.goto('/settings');
	await page.getByTestId('mail-template-add').click();
	const editor = page.getByTestId('mail-template-editor');
	await editor.getByTestId('mail-template-name').fill('Nueva');
	await editor.getByTestId('mail-template-subject').fill('Hola {{client_name}}');
	await page.getByRole('button', { name: 'Guardar plantilla' }).click();
	await expect.poll(() => body).toEqual({ name: 'Nueva', subject: 'Hola {{client_name}}', body: '' });
});

test('manual send asks which template to use, preselecting the invoice template, and shows the subject', async ({ page }) => {
	await withTemplates(page);
	let body: unknown = null;
	await page.route('**/api/v1/accounts/*/invoices/2/email', (route) => {
		body = route.request().postDataJSON();
		return route.fulfill(
			json({ id: 2, invoice_number: 'F-000002', date: '2026-02-11', client_id: 2, currency_code: 'VES', exchange_rate: 1, rate_currency_code: 'VES', emailed_at: '2026-11-26T10:00:00Z', emailed_to: 'facturacion@cliente-dos.example.com', email_mode: 'manual', emailed_via: 'Principal', emailed_template: 'Mensual' })
		);
	});
	await page.goto('/invoices');
	await page.getByText('F-000002').first().click();
	await page.getByTestId('invoice-send-email').click();

	const dialog = page.getByRole('alertdialog');
	const sender = dialog.getByTestId('confirm-select');
	const template = dialog.getByTestId('confirm-select-template');
	await expect(sender).toHaveValue('2');
	await expect(template).toHaveValue('2');
	await expect(dialog.getByTestId('confirm-hint')).toContainText('Asunto: Recordatorio F-000123');
	expect(await page.evaluate(noOverflow)).toBe(true);
	await template.selectOption('1');
	await expect(dialog.getByTestId('confirm-hint')).toContainText('Asunto: Cliente Ejemplo C.A. Factura F-000123 : 26/11/2026');
	await dialog.getByRole('button', { name: 'Enviar por correo' }).click();

	await expect(page.getByTestId('invoice-emailed')).toContainText('desde Principal');
	await expect(page.getByTestId('invoice-emailed')).toContainText('· plantilla Mensual');
	expect(body).toEqual({ sender_id: 2, mail_template_id: 1 });
});

test('manual send uses a single template directly and shows its subject', async ({ page }) => {
	await mockApi(page);
	await page.route('**/api/v1/accounts/*/mail-templates', (route) =>
		route.request().method() === 'GET' ? route.fulfill(json({ templates: [data.TEMPLATES.templates[0]] })) : route.fallback()
	);
	let body: unknown = null;
	await page.route('**/api/v1/accounts/*/invoices/2/email', (route) => {
		body = route.request().postDataJSON();
		return route.fulfill(json({ id: 2, invoice_number: 'F-000002', date: '2026-02-11', client_id: 2, currency_code: 'VES', exchange_rate: 1, rate_currency_code: 'VES' }));
	});
	await page.goto('/invoices');
	await page.getByText('F-000002').first().click();
	await page.getByTestId('invoice-send-email').click();
	const dialog = page.getByRole('alertdialog');
	await expect(dialog.getByTestId('confirm-select-template')).toHaveCount(0);
	await expect(dialog).toContainText('Asunto: Cliente Ejemplo C.A. Factura F-000123 : 26/11/2026');
	await dialog.getByRole('button', { name: 'Enviar por correo' }).click();
	await expect.poll(() => body).toEqual({ sender_id: 2, mail_template_id: 1 });
});

test('manual send without templates sends no template and shows no selector', async ({ page }) => {
	await mockApi(page);
	let body: unknown = null;
	await page.route('**/api/v1/accounts/*/invoices/2/email', (route) => {
		body = route.request().postDataJSON();
		return route.fulfill(json({ id: 2, invoice_number: 'F-000002', date: '2026-02-11', client_id: 2, currency_code: 'VES', exchange_rate: 1, rate_currency_code: 'VES' }));
	});
	await page.goto('/invoices');
	await page.getByText('F-000002').first().click();
	await page.getByTestId('invoice-send-email').click();
	const dialog = page.getByRole('alertdialog');
	await expect(dialog.getByTestId('confirm-select-template')).toHaveCount(0);
	await expect(dialog).not.toContainText('Asunto:');
	await dialog.getByRole('button', { name: 'Enviar por correo' }).click();
	await expect.poll(() => body).toEqual({ sender_id: 2 });
});

test('recurring form offers the mail template select with several templates', async ({ page }) => {
	await withTemplates(page);
	await page.goto('/clients');
	await page.getByTestId('client-recurring').first().click();
	await page.getByTestId('recurring-new').click();
	const select = page.getByTestId('recurring-mail-template');
	await expect(select).toBeVisible();
	await expect(select.locator('option').first()).toHaveText('Predeterminada (Mensual)');
	await expect(select.locator('option')).toHaveCount(3);
	expect(await page.evaluate(noOverflow)).toBe(true);
});

test('recurring form hides the mail template select with a single template', async ({ page }) => {
	await mockApi(page);
	await page.route('**/api/v1/accounts/*/mail-templates', (route) =>
		route.request().method() === 'GET' ? route.fulfill(json({ templates: [data.TEMPLATES.templates[0]] })) : route.fallback()
	);
	await page.goto('/clients');
	await page.getByTestId('client-recurring').first().click();
	await page.getByTestId('recurring-new').click();
	await expect(page.getByTestId('recurring-sender')).toBeVisible();
	await expect(page.getByTestId('recurring-mail-template')).toHaveCount(0);
});
