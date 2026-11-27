import { expect, test, type Page } from '@playwright/test';
import { mockApi } from './fixtures/session';

/** Review screenshots: only taken when BANK_SYNC_SHOTS names an existing directory (kept out of the repo). */
const DIR = process.env.BANK_SYNC_SHOTS;
const mobile = (page: Page) => (page.viewportSize()?.width ?? 0) < 768;

test.skip(!DIR, 'set BANK_SYNC_SHOTS to a directory to take the review screenshots');

test('screenshots of the bank sync UI', async ({ page }, testInfo) => {
	const name = testInfo.project.name;
	await mockApi(page);

	await page.goto('/bank-sync');
	await expect(page.getByText('Mostrando 1–3 de 3')).toBeVisible();
	await page.screenshot({ path: `${DIR}/admin-${name}.png`, fullPage: true });
	await page.getByRole('button', { name: 'Ver detalle' }).first().click();
	await expect(page.getByRole('dialog')).toBeVisible();
	await page.screenshot({ path: `${DIR}/admin-cycle-${name}.png` });

	await page.goto('/banks');
	await expect(page.getByText('Banesco operaciones principales').first()).toBeVisible();
	await expect(page.getByTestId('bank-sync-indicator')).toBeVisible();
	await page.screenshot({ path: `${DIR}/accounts-${name}.png`, fullPage: true });
	await page.getByRole('button', { name: 'Automatización' }).first().click();
	await expect(page.getByLabel('Usuario')).toHaveValue('ana.perez');
	await page.screenshot({ path: `${DIR}/config-${name}.png` });
	await page.getByRole('button', { name: 'Cerrar', exact: true }).last().click();

	if (mobile(page)) await page.getByRole('tab', { name: 'Sincronización' }).click();
	await expect(page.getByRole('heading', { name: 'Sincronización automática' })).toBeVisible();
	await page.getByRole('button', { name: 'Ver intentos (1)' }).nth(1).click();
	await page.screenshot({ path: `${DIR}/history-${name}.png`, fullPage: true });
});
