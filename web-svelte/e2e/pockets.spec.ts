import { expect, test, type Page, type Request } from '@playwright/test';
import { POCKET_MOVEMENTS, POCKETS } from './fixtures/data';
import { mockApi } from './fixtures/session';

const MOVEMENTS_URL = '**/api/v1/accounts/*/pockets/1/movements';

const mismatchReply = { error: { code: 'pocket.bank_amount_mismatch', message: 'El monto no coincide con el banco' } };

/** Answers the creation of movements with `replies` in order and records what was sent. */
async function interceptCreate(page: Page, ...replies: { status: number; body: unknown }[]): Promise<Request[]> {
	const sent: Request[] = [];
	await page.route(MOVEMENTS_URL, (route) => {
		if (route.request().method() !== 'POST') return route.fallback();
		const reply = replies[Math.min(sent.length, replies.length - 1)];
		sent.push(route.request());
		return route.fulfill({ status: reply.status, contentType: 'application/json', body: JSON.stringify(reply.body) });
	});
	return sent;
}

const created = { status: 201, body: { ...POCKET_MOVEMENTS[2], id: 40 } };

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

test('is reachable from the menu and lists every pocket with its balance', async ({ page }, testInfo) => {
	await page.goto('/');
	if ((testInfo.project.use.viewport?.width ?? 0) < 900) await page.getByRole('button', { name: 'Más', exact: true }).click();
	await page.getByRole('link', { name: 'Bolsillos' }).click();
	const cards = page.getByTestId('pocket-card');
	await expect(cards).toHaveCount(2);
	await expect(cards.first()).toContainText('$1.130,00');
	await cards.first().click();
	await expect(page).toHaveURL(/\/pockets\?id=1$/);
	await expect(page.getByTestId('pocket-balance')).toHaveText('$1.130,00');
	await page.goBack();
	await expect(cards).toHaveCount(2);
});

test('shows the totals and the signed history, and opens the receipts', async ({ page }) => {
	await page.goto('/pockets?id=1');
	await expect(page.getByText('$1.250,00')).toBeVisible();
	await expect(page.getByText('+$250,00')).toBeVisible();
	await expect(page.getByText('-$120,00')).toBeVisible();
	await expect(page.getByText('Comisión: $1,50')).toBeVisible();
	await expect(page.getByTestId('pocket-fees')).toHaveText('Comisiones pagadas: $1,50');
	await page.getByRole('button', { name: 'Archivos: 1' }).click();
	await expect(page.getByRole('dialog').getByText('comprobante-de-la-transferencia-de-marzo.pdf')).toBeVisible();
});

test('adds funds with a receipt and shows the new balance', async ({ page }) => {
	const sent = await interceptCreate(page, created);
	let uploads = 0;
	await page.route('**/pockets/1/movements/40/attachments', (route) => {
		uploads += 1;
		return route.fulfill({ status: 201, contentType: 'application/json', body: '[]' });
	});
	await page.goto('/pockets?id=1');
	await expect(page.getByTestId('pocket-balance')).toHaveText('$1.130,00');
	await page.route('**/api/v1/accounts/*/pockets/1', (route) =>
		route.fulfill({ contentType: 'application/json', body: JSON.stringify({ ...POCKETS[0], balance_cents: 118050 }) })
	);
	await page.getByRole('button', { name: 'Agregar fondos' }).click();
	const dialog = page.getByRole('dialog');
	await dialog.getByLabel(/Importe/).fill('50,50');
	await dialog.getByTestId('pocket-files').setInputFiles({ name: 'recibo.pdf', mimeType: 'application/pdf', buffer: Buffer.from('x') });
	await expect(dialog.getByText('recibo.pdf')).toBeVisible();
	await dialog.getByRole('button', { name: 'Guardar movimiento' }).click();
	await expect(dialog).toBeHidden();
	await expect(page.getByTestId('pocket-balance')).toHaveText('$1.180,50');
	expect(sent[0].postDataJSON()).toMatchObject({ kind: 'deposit', amount: 50.5, bank_movement_id: null, confirm_amount_mismatch: false });
	expect(uploads).toBe(1);
});

test('records the fee from either the fee or what arrived', async ({ page }) => {
	const sent = await interceptCreate(page, created);
	await page.goto('/pockets?id=1');
	await page.getByRole('button', { name: 'Agregar fondos' }).click();
	const dialog = page.getByRole('dialog');
	const fee = dialog.getByLabel(/^Comisión/);
	const received = dialog.getByLabel(/^Llega al bolsillo/);
	await expect(received).toBeDisabled();
	await dialog.getByLabel(/Importe/).fill('100');
	await fee.fill('0,5');
	await expect(received).toHaveValue('99,5');
	await received.click();
	await received.pressSequentially('99,71');
	await fee.focus();
	await expect(received).toHaveValue('99,71');
	await expect(fee).toHaveValue('0,29');
	await fee.fill('100');
	await expect(dialog.getByText('La comisión debe ser menor que el importe.')).toBeVisible();
	await dialog.getByRole('button', { name: 'Guardar movimiento' }).click();
	expect(sent).toHaveLength(0);
	await fee.fill('0,29');
	await dialog.getByRole('button', { name: 'Guardar movimiento' }).click();
	await expect(dialog).toBeHidden();
	expect(sent[0].postDataJSON()).toMatchObject({ kind: 'deposit', amount: 100, fee: 0.29 });
});

test('edits a stored movement with its fee', async ({ page }) => {
	await page.goto('/pockets?id=1');
	const row = page.getByText('Aporte de marzo').locator('xpath=ancestor::*[.//button[@aria-label="Editar"]][1]');
	await row.getByRole('button', { name: 'Editar' }).click();
	const dialog = page.getByRole('dialog');
	await expect(dialog.getByLabel(/Importe/)).toHaveValue('251,5');
	await expect(dialog.getByLabel(/^Comisión/)).toHaveValue('1,5');
	await expect(dialog.getByLabel(/^Llega al bolsillo/)).toHaveValue('250');
});

test('warns when a receipt fails, keeping the saved movement', async ({ page }) => {
	await interceptCreate(page, created);
	await page.route('**/pockets/1/movements/40/attachments', (route) =>
		route.fulfill({ status: 413, contentType: 'application/json', body: JSON.stringify({ error: { code: 'attachment.too_large', message: 'Archivo muy grande' } }) })
	);
	await page.goto('/pockets?id=1');
	await page.getByRole('button', { name: 'Agregar fondos' }).click();
	const dialog = page.getByRole('dialog');
	await dialog.getByLabel(/Importe/).fill('10');
	await dialog.getByTestId('pocket-files').setInputFiles({ name: 'recibo.pdf', mimeType: 'application/pdf', buffer: Buffer.from('x') });
	await dialog.getByRole('button', { name: 'Guardar movimiento' }).click();
	await expect(page.getByText(/El movimiento se guardó, pero los soportes/)).toBeVisible();
	await expect(dialog).toBeHidden();
});

test('does not send a withdrawal larger than the balance', async ({ page }) => {
	const sent = await interceptCreate(page, created);
	await page.goto('/pockets?id=1');
	await page.getByRole('button', { name: 'Retirar fondos' }).click();
	const dialog = page.getByRole('dialog');
	await expect(dialog.getByTestId('pocket-available')).toContainText('$1.130,00');
	await dialog.getByLabel(/Importe/).fill('1130,01');
	await expect(dialog.getByRole('alert')).toContainText('supera el saldo disponible');
	await expect(dialog.getByRole('button', { name: 'Guardar movimiento' })).toBeDisabled();
	await dialog.getByLabel(/Importe/).fill('1130');
	await dialog.getByRole('button', { name: 'Guardar movimiento' }).click();
	await expect(dialog).toBeHidden();
	expect(sent).toHaveLength(1);
	expect(sent[0].postDataJSON()).toMatchObject({ kind: 'withdrawal', amount: 1130 });
});

test('links a bank movement and asks before saving one that does not match', async ({ page }) => {
	const sent = await interceptCreate(page, { status: 422, body: mismatchReply }, created);
	await page.goto('/pockets?id=1');
	await page.getByRole('button', { name: 'Agregar fondos' }).click();
	await page.getByLabel(/Importe/).fill('10');
	await page.getByRole('button', { name: 'Vincular movimiento bancario' }).click();
	const free = page.waitForRequest((request) => request.url().includes('/bank-movements') && request.url().includes('status=UNMATCHED'));
	await page.getByLabel('Referencia (últimos dígitos)').fill('9000');
	expect((await free).url()).not.toContain('direction=');
	await page.getByRole('button', { name: 'Seleccionar', exact: true }).first().click();
	await expect(page.getByRole('button', { name: 'Desvincular' })).toBeVisible();
	await page.getByRole('button', { name: 'Guardar movimiento' }).click();
	const question = page.getByRole('alertdialog', { name: 'El movimiento bancario no coincide' });
	await expect(question).toContainText('El monto no coincide con el banco');
	await question.getByRole('button', { name: 'Guardar de todos modos' }).click();
	await expect(page.getByRole('dialog')).toBeHidden();
	expect(sent.map((request) => request.postDataJSON().confirm_amount_mismatch)).toEqual([false, true]);
	expect(sent[1].postDataJSON().bank_movement_id).toEqual(expect.any(Number));
});

test('refuses to delete a pocket with movements and deletes an empty one', async ({ page }) => {
	await page.goto('/pockets?id=1');
	await page.getByRole('button', { name: 'Más acciones' }).click();
	await expect(page.getByRole('menuitem', { name: /Eliminar bolsillo/ })).toBeDisabled();
	await page.goto('/pockets?id=2');
	await page.getByRole('button', { name: 'Más acciones' }).click();
	const request = page.waitForRequest((sent) => sent.method() === 'DELETE');
	await page.getByRole('menuitem', { name: /Eliminar bolsillo/ }).click();
	await page.getByRole('alertdialog').getByRole('button', { name: 'Eliminar' }).click();
	expect((await request).url()).toMatch(/\/pockets\/2$/);
	await expect(page).toHaveURL(/\/pockets$/);
});

test('a reconciled bank movement leads to its pocket', async ({ page }) => {
	await page.goto('/banks?tab=movements');
	await page.getByRole('link', { name: 'Ver bolsillo' }).click();
	await expect(page.getByTestId('pocket-balance')).toHaveText('$1.130,00');
});
