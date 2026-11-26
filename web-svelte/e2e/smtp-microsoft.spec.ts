import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test('Outlook personal creates the sender, then shows the device code without horizontal overflow', async ({ page }) => {
	await mockApi(page);
	let created: unknown = null;
	await page.route('**/api/v1/accounts/*/mail-senders', (route) => {
		if (route.request().method() === 'POST') created = route.request().postDataJSON();
		return route.fallback();
	});
	await page.goto('/settings');
	await page.getByTestId('mail-sender-add').click();
	const dialog = page.getByRole('dialog');
	await dialog.locator('#smtp-provider').selectOption('outlook_personal');
	await expect(dialog.locator('#smtp-port')).toHaveCount(0);
	const connect = dialog.getByRole('button', { name: /Conectar con Microsoft|Connect with Microsoft/ });
	await expect(connect).toBeDisabled();
	await dialog.getByLabel(/^(Nombre|Name)/).fill('Personal');
	await connect.click();
	await expect(page.getByTestId('ms-user-code')).toHaveText('ABCD1234');
	expect(created).toMatchObject({ name: 'Personal', auth_method: 'microsoft' });
	const link = page.locator('a[href="https://microsoft.com/devicelogin"]');
	await expect(link).toHaveAttribute('target', '_blank');
	await expect(link).toHaveAttribute('rel', /noopener/);
	const metrics = await page.evaluate(() => ({ scroll: document.documentElement.scrollWidth, inner: window.innerWidth }));
	expect(metrics.scroll).toBeLessThanOrEqual(metrics.inner);
});
