import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

test('S6 phone: the net balance hero is in the first viewport and the chart is within two screens', async ({ page }) => {
	await page.setViewportSize({ width: 360, height: 740 });
	await page.goto('/');
	const hero = page.getByTestId('kpi-hero');
	await expect(hero).toContainText('Balance neto');
	await expect(hero).toContainText('Por cobrar');
	await expect(hero).toContainText('Por pagar');
	await page.waitForLoadState('networkidle');
	const heroBox = (await hero.boundingBox())!;
	expect(heroBox.y + heroBox.height).toBeLessThanOrEqual(740);
	await expect(page.locator('main')).toContainText('Montos en');

	const chart = page.getByRole('heading', { name: /Cobrar y Pagar de los últimos 6 meses/ });
	await expect(chart).toBeVisible();
	const chartTop = await chart.evaluate((node) => node.getBoundingClientRect().top + window.scrollY);
	expect(chartTop).toBeLessThanOrEqual(740 * 2);

	// One column on phones.
	const receivable = (await page.getByTestId('kpi-receivable').boundingBox())!;
	const payable = (await page.getByTestId('kpi-payable').boundingBox())!;
	expect(Math.abs(receivable.x - payable.x)).toBeLessThan(2);
	expect(payable.y).toBeGreaterThan(receivable.y);
});

test('S6 desktop: hero and two compact cards with their amounts and the clients link', async ({ page }) => {
	await page.setViewportSize({ width: 1280, height: 800 });
	await page.goto('/');
	const hero = page.getByTestId('kpi-hero');
	const receivable = page.getByTestId('kpi-receivable');
	const payable = page.getByTestId('kpi-payable');
	await expect(hero).toContainText('Balance neto');
	await expect(receivable).toContainText('Facturado este mes');
	await expect(receivable).toContainText('Facturado total');
	await expect(receivable).toContainText('Notas de cobro del mes');
	await expect(payable).toContainText('Recibido este mes');
	await expect(payable).toContainText('Recibido total');
	await expect(payable).toContainText('Notas de pago del mes');
	await expect(receivable.getByRole('link', { name: /Clientes/ })).toHaveAttribute('href', '/clients');

	// Eight separate KPI cards are gone: three cards in one row.
	const [h, r, p] = await Promise.all([hero.boundingBox(), receivable.boundingBox(), payable.boundingBox()]);
	expect(Math.abs(h!.y - r!.y)).toBeLessThan(2);
	expect(Math.abs(r!.y - p!.y)).toBeLessThan(2);
	await expect(page.getByRole('main').getByRole('button', { name: 'Nueva nota de cobro' })).toBeVisible();
});
