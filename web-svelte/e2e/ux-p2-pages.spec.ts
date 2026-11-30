import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

test('S16 settings: the index links scroll to their section and the current one is marked', async ({ page }) => {
	await page.setViewportSize({ width: 1280, height: 800 });
	await page.goto('/settings');
	const index = page.getByRole('navigation', { name: 'Secciones de la configuración' });
	await expect(index).toBeVisible();
	await expect(index.getByRole('link', { name: 'Apariencia' })).toBeVisible();
	await expect(index.getByRole('link', { name: 'Datos del emisor' })).toBeVisible();
	await index.getByRole('link', { name: 'Datos del emisor' }).click();
	await expect(index.getByRole('link', { name: 'Datos del emisor' })).toHaveAttribute('aria-current', 'true');
	await expect(page.locator('#issuer')).toBeInViewport();
	await expect(index.locator('[aria-current="true"]')).toHaveCount(1);
});

test('S16 settings on a phone: sticky chips of at least 44 px scroll to the sections', async ({ page }) => {
	await page.setViewportSize({ width: 360, height: 740 });
	await page.goto('/settings');
	const index = page.getByRole('navigation', { name: 'Secciones de la configuración' });
	const chip = index.getByRole('link', { name: 'Datos del emisor' });
	await expect(chip).toBeVisible();
	expect((await chip.boundingBox())!.height).toBeGreaterThanOrEqual(44);
	await chip.click();
	await expect(page.locator('#issuer')).toBeInViewport();
	// Still stuck to the top once the smooth scroll settles (the section is in view while it is still moving).
	await expect.poll(async () => (await index.boundingBox())!.y).toBeLessThan(120);
	for (const choice of await page.locator('.choices .choice').all()) expect((await choice.boundingBox())!.height).toBeGreaterThanOrEqual(44);
});

test('S17 banks on a phone: delete lives in the "Más acciones" menu and the selected card is marked', async ({ page }) => {
	await page.setViewportSize({ width: 360, height: 740 });
	await page.goto('/banks');
	const card = page.locator('.accounts-card ul.cards > li').filter({ hasText: 'Mercantil USD' });
	await expect(card).toBeVisible();
	await expect(card.getByRole('button', { name: 'Eliminar' })).toHaveCount(0);
	await card.getByRole('button', { name: 'Más acciones' }).click();
	await expect(page.getByRole('menuitem', { name: 'Eliminar' })).toBeVisible();
	await page.keyboard.press('Escape');

	await card.getByText('Mercantil USD').click();
	await expect(card.locator('[aria-current="true"]')).toHaveCount(1);
	await expect(card.getByTestId('selected-check')).toBeVisible();
	await expect(page.locator('.accounts-card ul.cards > li [aria-current="true"]')).toHaveCount(1);
	// The plain text line is gone from the accounts tab (it stays for assistive technology only).
	await expect(page.getByText('Cuenta seleccionada: Mercantil USD')).toHaveClass(/sr-only/);
});

test('S17 banks on desktop: delete is in the menu of the row too', async ({ page }) => {
	await page.setViewportSize({ width: 1280, height: 800 });
	await page.goto('/banks');
	const row = page.locator('.accounts-card tr').filter({ hasText: 'Mercantil USD' });
	await expect(row.getByRole('button', { name: 'Eliminar' })).toHaveCount(0);
	await row.getByRole('button', { name: 'Más acciones' }).click();
	await expect(page.getByRole('menuitem', { name: 'Eliminar' })).toBeEnabled();
});

test('S18 dashboard: the recent table has no "Tipo" column and the control filters the rows', async ({ page }) => {
	await page.setViewportSize({ width: 1280, height: 800 });
	await page.goto('/');
	const card = page.locator('section.card', { has: page.getByRole('heading', { name: /Últimas notas de cobro/ }) });
	await expect(card.locator('tbody tr').first()).toBeVisible();
	await expect(card.getByRole('columnheader', { name: 'Tipo' })).toHaveCount(0);

	const all = await card.locator('tbody tr').count();
	await card.getByRole('button', { name: 'Pagos' }).click();
	await expect(card.getByRole('button', { name: 'Pagos' })).toHaveAttribute('aria-pressed', 'true');
	const rows = card.locator('tbody tr');
	expect(await rows.count()).toBeLessThanOrEqual(all);
	for (const marker of await rows.locator('.dir').all()) await expect(marker).toHaveAttribute('aria-label', 'Por pagar');

	await card.getByRole('button', { name: 'Cobros' }).click();
	for (const marker of await rows.locator('.dir').all()) await expect(marker).toHaveAttribute('aria-label', 'Por cobrar');

	await card.getByRole('button', { name: 'Pagos' }).click();
	await card.getByTestId('recent-see-all').click();
	await expect(page).toHaveURL(/\/payables/);
});
