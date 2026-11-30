import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test('the first Tab reaches the skip link and Enter moves focus to the main region', async ({ page }) => {
	await mockApi(page);
	await page.goto('/banks');
	await expect(page.locator('main#main')).toBeVisible();
	await page.keyboard.press('Tab');
	const skip = page.getByRole('link', { name: 'Saltar al contenido' });
	await expect(skip).toBeFocused();
	await expect(skip).toBeInViewport();
	await page.keyboard.press('Enter');
	await expect(page.locator('main#main')).toBeFocused();
});

test('a keyboard-focused button shows a 2 px outline', async ({ page }) => {
	await mockApi(page);
	await page.goto('/banks');
	await expect(page.locator('main#main')).toBeVisible();
	await page.keyboard.press('Tab');
	await page.keyboard.press('Tab');
	const outline = await page.evaluate(() => {
		const style = getComputedStyle(document.activeElement as Element);
		return { width: style.outlineWidth, style: style.outlineStyle };
	});
	expect(outline.style).toBe('solid');
	expect(outline.width).toBe('2px');
});

test.describe('reduced motion', () => {
	test.use({ viewport: { width: 390, height: 800 } });

	test('the bottom sheet animation is effectively disabled', async ({ page }) => {
		await page.emulateMedia({ reducedMotion: 'reduce' });
		await mockApi(page);
		await page.goto('/banks');
		await page.locator('.bottom-nav-host').getByRole('button', { name: 'Más' }).click();
		const sheet = page.getByRole('dialog', { name: 'Más opciones' });
		await expect(sheet).toBeVisible();
		const duration = await sheet.evaluate((node) => parseFloat(getComputedStyle(node).animationDuration));
		expect(duration).toBeLessThan(0.05);
	});
});

test('a slow session shows the shell skeleton instead of a blank splash', async ({ page }) => {
	await mockApi(page);
	// Delay only the session endpoint (registered after mockApi, so it wins).
	await page.route('**/api/v1/me', async (route) => {
		await new Promise((resolve) => setTimeout(resolve, 1500));
		await route.fallback();
	});
	await page.goto('/banks');
	await expect(page.getByTestId('shell-skeleton')).toBeVisible();
	await expect(page.getByText('Facturador…')).toHaveCount(0);
	await expect(page.locator('main#main')).toBeVisible({ timeout: 10_000 });
});
