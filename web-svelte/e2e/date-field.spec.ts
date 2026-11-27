import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

const MASK = /mm\/dd\/yyyy/i;

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

function todayDisplay(): string {
	const now = new Date();
	const pad = (n: number) => String(n).padStart(2, '0');
	return `${pad(now.getDate())}/${pad(now.getMonth() + 1)}/${now.getFullYear()}`;
}

test('invoice filter dates are typed as digits and shown as dd/mm/aaaa', async ({ page }) => {
	await page.goto('/invoices');
	await page.waitForLoadState('networkidle');
	const phone = (page.viewportSize()?.width ?? 0) < 640;
	if (phone) await page.getByRole('button', { name: /Filtros/ }).click();
	const from = page.locator('#filter-from');
	await expect(from).toHaveAttribute('placeholder', 'dd/mm/aaaa');

	const requests: string[] = [];
	page.on('request', (request) => {
		if (request.url().includes('date_from=')) requests.push(request.url());
	});
	await from.click();
	await page.keyboard.type('27112026');
	await expect(from).toHaveValue('27/11/2026');
	await from.blur();
	await expect.poll(() => requests.some((url) => url.includes('date_from=2026-11-27'))).toBe(true);
	await expect(page.locator('body')).not.toContainText(MASK);
});

test('an impossible date is flagged and does not filter', async ({ page }) => {
	await page.goto('/invoices');
	await page.waitForLoadState('networkidle');
	if ((page.viewportSize()?.width ?? 0) < 640) await page.getByRole('button', { name: /Filtros/ }).click();
	const from = page.locator('#filter-from');
	await from.click();
	await page.keyboard.type('31022026');
	await from.blur();
	await expect(from).toHaveAttribute('aria-invalid', 'true');
	await expect(page.getByText('Fecha inválida. Use el formato dd/mm/aaaa')).toBeVisible();
});

test('the editor issue date shows today as dd/mm/aaaa', async ({ page }) => {
	await page.goto('/editor');
	await page.waitForLoadState('networkidle');
	await expect(page.locator('#editor-date')).toHaveValue(todayDisplay());
	await expect(page.locator('body')).not.toContainText(MASK);
	const placeholders = await page.locator('input').evaluateAll((nodes) => nodes.map((n) => (n as HTMLInputElement).placeholder));
	expect(placeholders.some((p) => MASK.test(p))).toBe(false);
});

test('bank movement filters use the masked date field', async ({ page }) => {
	await page.goto('/banks');
	await page.waitForLoadState('networkidle');
	if ((page.viewportSize()?.width ?? 0) < 768) {
		await page.getByRole('tab', { name: 'Movimientos' }).click();
		await page.getByRole('button', { name: /Filtros/ }).click();
	}
	const from = page.locator('#mv-from');
	await expect(from).toBeVisible();
	await expect(from).toHaveAttribute('placeholder', 'dd/mm/aaaa');
	await from.click();
	await page.keyboard.type('01122026');
	await expect(from).toHaveValue('01/12/2026');
});
