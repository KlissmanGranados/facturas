import { expect, test } from '@playwright/test';
import { MOVEMENTS } from './fixtures/data';
import { mockApi } from './fixtures/session';

async function interceptMovementExport(page: import('@playwright/test').Page): Promise<() => unknown> {
	let body: unknown;
	await page.route('**/movements/export', async (route) => {
		const requestBody = route.request().postDataJSON();
		body = requestBody;
		await route.fulfill({
			status: 202,
			contentType: 'application/json',
			body: JSON.stringify({
				id: 41,
				status: 'processing',
				file_name: requestBody.file_name,
				invoice_count: 0,
				size_bytes: null,
				created_at: '2026-11-21T15:30:00Z',
				finished_at: null,
				expires_at: null,
				error_code: null
			})
		});
	});
	return () => body;
}

test.beforeEach(async ({ page }) => {
	await mockApi(page);
	await page.goto('/banks');
	await page.getByRole('tab', { name: 'Movimientos' }).click();
	await expect(page.getByText('cliente número 1 por').first()).toBeVisible();
});

test('export selected queues only the selected movement IDs and shows processing feedback', async ({ page }) => {
	const requestBody = await interceptMovementExport(page);
	const boxes = page.getByRole('checkbox', { name: 'Seleccionar fila' });
	await boxes.nth(0).check();
	await boxes.nth(1).check();
	await page.getByRole('button', { name: /Exportar seleccionados/ }).click();
	await expect(page.getByText('Estamos procesando su reporte')).toBeVisible();
	expect(requestBody()).toEqual({
		movement_ids: [MOVEMENTS[0].id, MOVEMENTS[1].id],
		file_name: expect.stringMatching(/^movimientos_\d{4}-\d{2}-\d{2}\.csv$/)
	});
});

test('export all queues the active movement filter without loading more pages', async ({ page }) => {
	const requestBody = await interceptMovementExport(page);
	const filterToggle = page.getByRole('button', { name: 'Filtros' });
	if (await filterToggle.count()) await filterToggle.click();
	await page.locator('#mv-status').selectOption('MATCHED');
	await page.locator('#mv-direction').selectOption('credit');
	await page.locator('#mv-q').fill('REF-123');
	await page.locator('#mv-amount').fill('12.50');
	let movementSearches = 0;
	page.on('request', (request) => {
		if (request.method() === 'GET' && request.url().includes('/bank-movements')) movementSearches += 1;
	});
	await page.getByRole('button', { name: 'Exportar todos' }).click();
	await expect(page.getByText('Estamos procesando su reporte')).toBeVisible();
	expect(requestBody()).toEqual({
		filter: { status: 'MATCHED', direction: 'credit', q: 'REF-123', amount: '12.50' },
		file_name: expect.stringMatching(/^movimientos_\d{4}-\d{2}-\d{2}\.csv$/)
	});
	expect(movementSearches).toBe(0);
});
