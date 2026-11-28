import { expect, test } from '@playwright/test';
import { mockApi, openFirstClientRecurring } from './fixtures/session';

const noOverflow = () => document.documentElement.scrollWidth <= window.innerWidth;

test('settings lists the senders with their badges and no horizontal overflow', async ({ page }) => {
	await mockApi(page);
	await page.goto('/settings');
	const section = page.getByTestId('mail-senders');
	await expect(section.getByTestId('mail-sender-name')).toHaveCount(2);
	await expect(section.getByText('Principal', { exact: true })).toBeVisible();
	await expect(section.getByText('Predeterminado', { exact: true })).toBeVisible();
	await expect(section.getByText('Requiere reconexión')).toBeVisible();
	await expect(section.getByText('Desactivado')).toBeVisible();
	// Only the non-default sender can be marked as default.
	await expect(section.getByTestId('mail-sender-default')).toHaveCount(1);
	await expect(section.getByRole('button', { name: 'Agregar remitente' })).toBeVisible();
	expect(await page.evaluate(noOverflow)).toBe(true);
});

test('deleting a sender in use shows the server message', async ({ page }) => {
	await mockApi(page);
	await page.route('**/api/v1/accounts/*/mail-senders/2', (route) =>
		route.request().method() === 'DELETE'
			? route.fulfill({ status: 409, contentType: 'application/json', body: JSON.stringify({ error: { code: 'mail_sender.in_use', message: 'En uso por las plantillas: Mensual' } }) })
			: route.fallback()
	);
	await page.goto('/settings');
	await page.getByTestId('mail-senders').getByRole('button', { name: 'Eliminar' }).nth(1).click();
	await page.getByRole('alertdialog').getByRole('button', { name: 'Eliminar' }).click();
	await expect(page.getByText('En uso por las plantillas: Mensual')).toBeVisible();
});

test('manual send asks which sender to use, preselecting the template sender', async ({ page }) => {
	await mockApi(page);
	let body: unknown = null;
	await page.route('**/api/v1/accounts/*/invoices/2/email', (route) => {
		body = route.request().postDataJSON();
		return route.fulfill({
			status: 200,
			contentType: 'application/json',
			body: JSON.stringify({ id: 2, invoice_number: 'F-000002', date: '2026-02-11', client_id: 2, currency_code: 'VES', exchange_rate: 1, rate_currency_code: 'VES', emailed_at: '2026-11-26T10:00:00Z', emailed_to: 'facturacion@cliente-dos.example.com', email_mode: 'manual', emailed_via: 'Principal' })
		});
	});
	await page.goto('/invoices');
	await page.getByText('F-000002').first().click();
	await page.getByTestId('invoice-send-email').click();

	const dialog = page.getByRole('alertdialog');
	const select = dialog.getByTestId('confirm-select');
	await expect(select).toBeVisible();
	await expect(select).toHaveValue('2');
	expect(await page.evaluate(noOverflow)).toBe(true);
	await select.selectOption('1');
	await dialog.getByRole('button', { name: 'Enviar por correo' }).click();

	await expect(page.getByTestId('invoice-emailed')).toContainText('desde Principal');
	expect(body).toEqual({ sender_id: 1 });
});

test('manual send skips the selector with a single sender', async ({ page }) => {
	await mockApi(page);
	await page.route('**/api/v1/accounts/*/mail-senders', (route) =>
		route.request().method() === 'GET'
			? route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ senders: [{ id: 5, name: 'Único', is_default: true, host: 'h', port: 587, tls: 'starttls', from_email: 'a@b.co', enabled: true, password_set: true }], microsoft_available: true }) })
			: route.fallback()
	);
	let body: unknown = null;
	await page.route('**/api/v1/accounts/*/invoices/2/email', (route) => {
		body = route.request().postDataJSON();
		return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ id: 2, invoice_number: 'F-000002', date: '2026-02-11', client_id: 2, currency_code: 'VES', exchange_rate: 1, rate_currency_code: 'VES' }) });
	});
	await page.goto('/invoices');
	await page.getByText('F-000002').first().click();
	await page.getByTestId('invoice-send-email').click();
	const dialog = page.getByRole('alertdialog');
	await expect(dialog).toBeVisible();
	await expect(dialog.getByTestId('confirm-select')).toHaveCount(0);
	await dialog.getByRole('button', { name: 'Enviar por correo' }).click();
	await expect.poll(() => body).toEqual({ sender_id: 5 });
});

test('template form offers the sender select when there are several senders', async ({ page }) => {
	await mockApi(page);
	await page.goto('/clients');
	await openFirstClientRecurring(page);
	await page.getByTestId('recurring-new').click();
	const select = page.getByTestId('recurring-sender');
	await expect(select).toBeVisible();
	await expect(select.locator('option').first()).toHaveText('Predeterminado (Principal)');
	await expect(select.locator('option')).toHaveCount(3);
	expect(await page.evaluate(noOverflow)).toBe(true);
});
