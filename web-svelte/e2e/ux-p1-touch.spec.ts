import { expect, test, type Page } from '@playwright/test';
import { mockApi } from './fixtures/session';

const width = (page: Page) => page.viewportSize()?.width ?? 0;
const phone = (page: Page) => width(page) < 640;

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

test('the payables list is titled as payment notes', async ({ page }) => {
	await page.goto('/payables');
	await expect(page.getByRole('heading', { name: 'Todas las notas de pago' })).toBeVisible();
	await expect(page.getByText('Todas las notas de cobro')).toHaveCount(0);
});

test('the receivables list keeps its own title', async ({ page }) => {
	await page.goto('/invoices');
	await expect(page.getByRole('heading', { name: 'Todas las notas de cobro' })).toBeVisible();
});

/** Heights of the visible checkboxes/radios (their label when they have one) and, on coarse pointers, buttons below 44 px. */
async function undersized(page: Page): Promise<string[]> {
	return page.evaluate(() => {
		const coarse = matchMedia('(pointer: coarse)').matches;
		const visible = (el: Element) => {
			const box = el.getBoundingClientRect();
			return box.width > 0 && box.height > 0;
		};
		const out: string[] = [];
		for (const input of document.querySelectorAll<HTMLInputElement>('input[type=checkbox], input[type=radio]')) {
			if (!visible(input)) continue;
			const target = input.closest('label') ?? input;
			if (target.getBoundingClientRect().height < 43.5) out.push(`input:${input.getAttribute('aria-label') ?? input.name ?? input.dataset.testid}`);
		}
		if (coarse) {
			for (const button of document.querySelectorAll<HTMLElement>('main button, main .btn')) {
				if (!visible(button) || button.classList.contains('sr-only') || button.getAttribute('aria-hidden') === 'true') continue;
				if (button.getBoundingClientRect().height < 43.5) out.push(`button:${button.textContent?.trim() || button.getAttribute('aria-label')}`);
			}
		}
		return out;
	});
}

test('checkboxes and radios on the list have a 44 px target', async ({ page }) => {
	test.skip(width(page) >= 900, 'touch layouts only');
	await page.goto('/invoices');
	await expect(page.getByRole('heading', { name: 'Todas las notas de cobro' })).toBeVisible();
	if (phone(page)) await page.getByTestId('selection-start').click();
	expect(await undersized(page)).toEqual([]);
});

test('checkboxes and radios in the editor have a 44 px target', async ({ page }) => {
	test.skip(width(page) >= 900, 'touch layouts only');
	await page.goto('/editor');
	await expect(page.getByRole('radio').first()).toBeVisible();
	// Phones fold Impuestos, Retenciones, Notas and Adjuntos: open them so their controls are measured too.
	// The list shrinks as sections open, so always take the first still-folded toggle.
	const folded = page.locator('button.toggle[aria-expanded="false"]');
	while ((await folded.count()) > 0) await folded.first().click();
	expect(await undersized(page)).toEqual([]);
});

test('phones enter selection mode, toggle a card and leave it', async ({ page }) => {
	test.skip(!phone(page), 'selection mode is phone only');
	await page.goto('/invoices');
	await expect(page.getByTestId('selection-start')).toBeVisible();
	await expect(page.getByRole('checkbox')).toHaveCount(0);

	await page.getByTestId('selection-start').click();
	await expect(page.getByRole('checkbox').first()).toBeVisible();
	const card = page.locator('ul.cards > li').first();
	await card.click({ position: { x: 20, y: 6 } });
	await expect(page.getByRole('checkbox').first()).toBeChecked();
	await expect(page.getByRole('region', { name: /seleccionada/ })).toBeVisible();

	await page.getByTestId('selection-done').click();
	await expect(page.getByRole('checkbox')).toHaveCount(0);
	await expect(page.getByTestId('selection-start')).toBeVisible();
});

test('desktop keeps the checkbox column', async ({ page }) => {
	test.skip(width(page) < 900, 'desktop only');
	await page.goto('/invoices');
	await expect(page.getByRole('checkbox', { name: 'Seleccionar todas / ninguna' })).toBeVisible();
	await expect(page.getByTestId('selection-start')).toHaveCount(0);
});

test('the banks tabs scroll and keep the active tab fully visible', async ({ page }) => {
	test.skip(width(page) > 400, 'only the narrowest phones overflow the tabs');
	await page.goto('/banks');
	const strip = page.getByRole('tablist');
	await expect(strip).toBeVisible();
	expect(await strip.evaluate((el) => el.scrollWidth > el.clientWidth)).toBe(true);
	expect(await strip.evaluate((el) => getComputedStyle(el).scrollSnapType)).toContain('x');

	await strip.getByRole('tab', { name: 'Movimientos' }).click();
	const inside = await strip.evaluate((el) => {
		const tab = el.querySelector<HTMLElement>('[aria-selected="true"]')!;
		const a = tab.getBoundingClientRect();
		const b = el.getBoundingClientRect();
		return a.left >= b.left - 1 && a.right <= b.right + 1 && a.height >= 43.5;
	});
	expect(inside).toBe(true);
});
