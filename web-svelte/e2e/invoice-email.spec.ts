import { expect, test } from '@playwright/test';
import * as data from './fixtures/data';
import { mockApi } from './fixtures/session';

const json = (body: unknown, status = 200) => ({ status, contentType: 'application/json', body: JSON.stringify(body) });

/** The second invoice (its client has a billing email) with an earlier email attempt whose outcome was never stored. */
async function withUnconfirmedInvoice(page: import('@playwright/test').Page) {
	await mockApi(page);
	const unconfirmed = (invoice: (typeof data.INVOICES)[number]) => (invoice.id === 2 ? { ...invoice, email_unconfirmed: true } : invoice);
	await page.route('**/api/v1/accounts/*/invoices**', (route) => {
		const request = route.request();
		const path = new URL(request.url()).pathname;
		if (request.method() !== 'GET') return route.fallback();
		if (/\/invoices\/2$/.test(path)) return route.fulfill(json(unconfirmed(data.INVOICES.find((invoice) => invoice.id === 2)!)));
		if (/\/invoices$/.test(path)) return route.fulfill(json(data.INVOICES.filter((invoice) => invoice.direction === (new URL(request.url()).searchParams.get('direction') ?? 'issued')).map(unconfirmed)));
		return route.fallback();
	});
}

test('an unconfirmed invoice shows the warning and the resend action, and confirming sends once with confirm_resend', async ({ page, viewport }) => {
	test.skip((viewport?.width ?? 0) >= 640, 'phone viewports only');
	await withUnconfirmedInvoice(page);
	const bodies: unknown[] = [];
	await page.route('**/api/v1/accounts/*/invoices/2/email', (route) => {
		bodies.push(route.request().postDataJSON());
		return route.fulfill(json({ ...data.INVOICES.find((invoice) => invoice.id === 2)!, emailed_at: '2026-11-26T10:00:00Z', emailed_to: 'facturacion@cliente-dos.example.com', email_mode: 'manual', email_unconfirmed: false }));
	});

	await page.goto('/invoices');
	// In the list the invoice does not read as plainly unsent.
	await expect(page.getByTestId('invoice-unconfirmed-badge').first()).toContainText('Envío sin confirmar');
	await page.getByText('F-000002').first().click();

	const dialog = page.getByRole('dialog');
	const warning = dialog.getByTestId('invoice-email-unconfirmed');
	await expect(warning).toContainText('Aviso');
	await expect(warning).toContainText('se desconoce su resultado');
	await expect(warning).toHaveAttribute('role', 'alert');
	await expect(dialog.getByTestId('invoice-unsent-badge')).toHaveCount(0);
	await expect(dialog.getByTestId('invoice-email-error')).toHaveCount(0);
	const action = dialog.getByTestId('invoice-send-email');
	await expect(action).toHaveText('Enviar de nuevo por correo');
	await action.click();

	const confirm = page.getByRole('alertdialog');
	await expect(confirm).toContainText('Es posible que el cliente ya haya recibido la nota F-000002');
	await expect(confirm).toContainText('Al confirmar se envía de nuevo');
	await expect(confirm).not.toContainText('Solo se puede enviar una vez');
	expect(bodies).toHaveLength(0);
	await confirm.getByRole('button', { name: 'Enviar de nuevo por correo' }).click();

	await expect(page.getByTestId('invoice-emailed')).toBeVisible();
	expect(bodies).toHaveLength(1);
	expect(bodies[0]).toMatchObject({ confirm_resend: true });
});
