import { expect, test } from '@playwright/test';
import { mockApi } from './fixtures/session';

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

// Between 640 and 1199 px the actions column of the table is sticky (z-index 1) and holds the menu, so every following row's
// actions cell used to paint above an open menu; phones use cards and a bottom sheet, wide desktops a plain column.
test('the open row menu of a row that is not the last is above the rows that follow, and an item is activated by pointer', async ({ page }) => {
	await page.goto('/invoices');
	const rows = page.locator('tbody tr, ul.cards > li');
	await expect(rows).toHaveCount(4);
	const row = rows.nth(0);
	await row.getByRole('button', { name: 'Más acciones' }).click();
	const edit = page.getByRole('menuitem', { name: /Editar/ });
	await expect(edit).toBeVisible();
	// Phones show a bottom sheet; in the table every point of every item must hit the menu, not a later row's button.
	if ((page.viewportSize()?.width ?? 0) >= 640) {
		const items = page.getByRole('menuitem');
		for (let index = 0; index < (await items.count()); index++) {
			const hits = await items.nth(index).evaluate((item) => {
				const box = item.getBoundingClientRect();
				return [0.1, 0.5, 0.9].map((fraction) => {
					const top = document.elementFromPoint(box.x + box.width * fraction, box.y + box.height / 2);
					return top !== null && item.contains(top);
				});
			});
			expect(hits).toEqual([true, true, true]);
		}
	}
	await edit.click();
	await expect(page).toHaveURL(/\/editor/);
});
