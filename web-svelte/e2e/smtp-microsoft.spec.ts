import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test('Outlook personal shows the device code without horizontal overflow', async ({ page }) => {
	await mockApi(page);
	await page.goto('/settings');
	await page.locator('#smtp-provider').selectOption('outlook_personal');
	await expect(page.locator('#smtp-port')).toHaveCount(0);
	await page.getByRole('button', { name: /Conectar con Microsoft|Connect with Microsoft/ }).click();
	await expect(page.getByTestId('ms-user-code')).toHaveText('ABCD1234');
	const link = page.locator('a[href="https://microsoft.com/devicelogin"]');
	await expect(link).toHaveAttribute('target', '_blank');
	await expect(link).toHaveAttribute('rel', /noopener/);
	const metrics = await page.evaluate(() => ({ scroll: document.documentElement.scrollWidth, inner: window.innerWidth }));
	expect(metrics.scroll).toBeLessThanOrEqual(metrics.inner);
});
