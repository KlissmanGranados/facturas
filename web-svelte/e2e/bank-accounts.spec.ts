import { expect, test, type Locator, type Page } from '@playwright/test';
import { mockApi } from './fixtures/session';

test.beforeEach(async ({ page }) => {
	await mockApi(page);
	await page.goto('/banks');
	await expect(page.getByText('Banesco operaciones principales').first()).toBeVisible();
});

/** Opens the row menu. Menus close on any scroll, and a table wider than the viewport scrolls sideways to reach the button, so scroll first and wait a frame. */
async function openRowMenu(page: Page, row: Locator): Promise<void> {
	const more = row.getByRole('button', { name: 'Más acciones' });
	await more.scrollIntoViewIfNeeded();
	await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
	await more.click();
}

test('an account with movements has a disabled delete button that states the reason', async ({ page }) => {
	const row = page.locator('tr, li').filter({ hasText: 'Banesco operaciones principales' });
	await openRowMenu(page, row);
	const remove = page.getByRole('menuitem', { name: 'Eliminar' });
	await expect(remove).toBeDisabled();
	await expect(remove).toHaveAttribute('title', 'No se puede eliminar: tiene 6 movimientos');
});

test('an account without movements can still be deleted', async ({ page }) => {
	const row = page.locator('tr, li').filter({ hasText: 'Mercantil USD' });
	await openRowMenu(page, row);
	const remove = page.getByRole('menuitem', { name: 'Eliminar' });
	await expect(remove).toBeEnabled();
	const deleted = page.waitForRequest((request) => request.method() === 'DELETE' && request.url().endsWith('/bank-accounts/2'));
	await remove.click();
	await page.getByRole('alertdialog').getByRole('button', { name: 'Eliminar' }).click();
	await deleted;
});

test('imports and movements offer no delete or ignore action', async ({ page }) => {
	if ((page.viewportSize()?.width ?? 0) < 768) await page.getByRole('tab', { name: 'Movimientos' }).click();
	await expect(page.getByRole('button', { name: 'Ignorar' })).toHaveCount(0);
	await expect(page.getByRole('button', { name: 'Restaurar' })).toHaveCount(0);
	await expect(page.getByText('Ignorado')).toHaveCount(0);
});

test('the account number is shown masked and never in full', async ({ page }) => {
	const row = page.locator('tr, li').filter({ hasText: 'Banesco operaciones principales' });
	// The number column is hidden on phones; the table shows it from the tablet layout up.
	if ((page.viewportSize()?.width ?? 0) >= 640) await expect(row.getByText('•••• 4508')).toBeVisible();
	await expect(page.getByText('0195101951024508')).toHaveCount(0);
});
