import { expect, test, type Page } from '@playwright/test';
import { mockApi } from './fixtures/session';

/*
 * Small mobile and usability defects (audit T16, S34/S35): what only a browser can show. The units behind them
 * (menu width rule, unsaved-settings flag, dashboard day clock) are tested with vitest.
 */

const json = (body: unknown, status = 200) => ({ status, contentType: 'application/json', body: JSON.stringify(body) });
/** Long enough to wrap to several lines on a phone, as a real server message can. */
const LONG_ERROR = 'El servidor no pudo completar la operación en este momento; revisa tu conexión e inténtalo de nuevo en unos minutos.';
/** The bottom navigation's button that opens the «more» sheet (its name gains the unsaved text while the mark shows). */
const moreButton = (page: Page) => page.locator('.bottom-nav button[aria-haspopup="dialog"]');
const width = (page: Page) => page.viewportSize()?.width ?? 0;

/** Opens the new-client dialog while the clients list is still loading, then fails the list: an error toast over the dialog. */
async function toastOverDialog(page: Page): Promise<void> {
	let release!: () => void;
	const gate = new Promise<void>((done) => (release = done));
	await mockApi(page);
	await page.route('**/api/v1/accounts/*/clients', async (route) => {
		if (route.request().method() !== 'GET') return route.fallback();
		await gate;
		return route.fulfill(json({ error: { code: 'internal', message: LONG_ERROR } }, 500));
	});
	await page.goto('/clients');
	await page.getByRole('button', { name: 'Nuevo cliente' }).first().click();
	await expect(page.getByRole('dialog')).toBeVisible();
	release();
	await expect(page.locator('.toast.error')).toBeVisible();
}

test.describe('S34 toasts and the editor bar', () => {
	test('a toast never covers the footer buttons of an open dialog', async ({ page }) => {
		await toastOverDialog(page);
		// A footer taller than the usual one (buttons that wrap, a notice above them), as in the dialogs with several actions.
		await page.addStyleTag({ content: 'dialog footer, [role="dialog"] footer { padding-bottom: 90px !important; }' });
		const toast = (await page.locator('.toast.error').boundingBox())!;
		const buttons = page.getByRole('dialog').locator('footer button');
		const count = await buttons.count();
		expect(count).toBeGreaterThan(0);
		for (let index = 0; index < count; index++) {
			const box = (await buttons.nth(index).boundingBox())!;
			const apart = toast.y + toast.height <= box.y || box.y + box.height <= toast.y || toast.x + toast.width <= box.x || box.x + box.width <= toast.x;
			expect(apart, `footer button ${index} is not covered`).toBe(true);
		}
		// Still announced.
		await expect(page.locator('.toasts')).toHaveAttribute('aria-live', 'polite');
	});

	test('with no overlay open the toast keeps its place', async ({ page }) => {
		test.skip(width(page) < 900, 'phones sit above the bars, covered by the S4 spec');
		await mockApi(page);
		await page.route('**/api/v1/accounts/*/clients', (route) => (route.request().method() === 'GET' ? route.fulfill(json({ error: { code: 'internal', message: 'Boom' } }, 500)) : route.fallback()));
		await page.goto('/clients');
		const toast = (await page.locator('.toast.error').boundingBox())!;
		expect(page.viewportSize()!.height - (toast.y + toast.height)).toBeCloseTo(20, 0);
	});

	test('the editor bar reaches the bottom edge with the safe area as padding, and the page reserves its height', async ({ page }) => {
		test.skip(width(page) >= 900, 'the bar is fixed on phones and tablets only');
		await mockApi(page);
		// A default withholding in a currency the note cannot use: the form starts blocked, so a save attempt shows the reason row.
		await page.route('**/api/v1/accounts/*/withholdings*', (route) =>
			route.fulfill({
				contentType: 'application/json',
				body: JSON.stringify([{ id: 7, name: 'Retención en euros', rate: 75, base: 'taxes', subtrahend: 10, subtrahend_currency_code: 'EUR', subtrahend_currency_symbol: '€', is_default: true, active: true }])
			})
		);
		await page.goto('/editor');
		const bar = page.locator('.action-bar');
		await expect(bar).toBeVisible();

		const rule = await page.evaluate(() => {
			const walk = (rules: CSSRuleList): { bottom: string; paddingBottom: string } | null => {
				for (const rule of Array.from(rules)) {
					if (rule instanceof CSSStyleRule && rule.selectorText.includes('.action-bar') && rule.style.position === 'fixed') return { bottom: rule.style.bottom, paddingBottom: rule.style.paddingBottom };
					if ('cssRules' in rule) {
						const found = walk((rule as CSSGroupingRule).cssRules);
						if (found) return found;
					}
				}
				return null;
			};
			for (const sheet of Array.from(document.styleSheets)) {
				const found = walk(sheet.cssRules);
				if (found) return found;
			}
			return null;
		});
		expect(rule?.bottom).toBe('0px');
		expect(rule?.paddingBottom).toContain('safe-area-inset-bottom');

		const reserved = () => page.locator('.panes').evaluate((el) => Number.parseFloat(getComputedStyle(el).paddingBottom));
		const barHeight = async () => (await bar.boundingBox())!.height;
		const edge = async () => {
			const box = (await bar.boundingBox())!;
			return box.y + box.height;
		};
		expect(await edge()).toBeCloseTo(page.viewportSize()!.height, 0);
		expect(await reserved()).toBeCloseTo(await barHeight(), 0);

		// Attempting a save shows the reason row: the bar grows and so does the reserved space.
		const before = await barHeight();
		await bar.getByRole('button', { name: 'Guardar nota' }).click();
		await expect(bar.getByTestId('save-blocked-reason')).toBeVisible();
		expect(await barHeight()).toBeGreaterThan(before);
		await expect.poll(reserved).toBeCloseTo(await barHeight(), 0);
		expect(await edge()).toBeCloseTo(page.viewportSize()!.height, 0);
	});
});

test.describe('S35 usability', () => {
	test('inputs compute to 16px on a coarse pointer at tablet width and keep their size on a fine pointer', async ({ browser }, info) => {
		test.skip(info.project.name !== '768', 'builds its own contexts');
		const fontSizeOf = async (options: Parameters<typeof browser.newContext>[0]) => {
			const context = await browser.newContext(options);
			const page = await context.newPage();
			await mockApi(page);
			await page.goto('/clients');
			await page.getByRole('button', { name: 'Nuevo cliente' }).first().click();
			const size = await page.getByRole('dialog').locator('input.input').first().evaluate((el) => Number.parseFloat(getComputedStyle(el).fontSize));
			await context.close();
			return size;
		};
		expect(await fontSizeOf({ viewport: { width: 820, height: 1180 }, hasTouch: true, isMobile: true })).toBeGreaterThanOrEqual(16);
		expect(await fontSizeOf({ viewport: { width: 1280, height: 800 }, hasTouch: false, isMobile: false })).toBeLessThan(16);
	});

	test('numeric fields ask for a numeric keyboard and the client contact fields for the email and phone keyboards without autofill', async ({ page }) => {
		await mockApi(page);
		await page.goto('/taxes');
		await page.getByRole('button', { name: 'Nuevo impuesto' }).click();
		const dialog = page.getByRole('dialog', { name: /Nuevo impuesto/ });
		const rate = dialog.locator('#tax-form-rate');
		await expect(rate).toHaveAttribute('inputmode', 'decimal');
		await expect(rate).toHaveAttribute('autocomplete', 'off');
		await dialog.getByLabel('Nombre').fill('IVA especial');
		await rate.fill('12.5');
		const request = page.waitForRequest((r) => r.method() === 'POST' && r.url().includes('/taxes'));
		await dialog.getByRole('button', { name: /Guardar/ }).click();
		expect((await request).postDataJSON().rate).toBe(12.5);
		await expect(page.getByRole('dialog')).toHaveCount(0);

		await page.goto('/clients');
		await page.getByRole('button', { name: 'Nuevo cliente' }).first().click();
		const form = page.getByRole('dialog');
		await expect(form.locator('input[type="email"]').first()).toHaveAttribute('autocomplete', 'off');
		await expect(form.locator('input[type="email"]').first()).toHaveAttribute('inputmode', 'email');
		await expect(form.locator('input[type="tel"]')).toHaveAttribute('autocomplete', 'off');
		await expect(form.locator('input[type="tel"]')).toHaveAttribute('inputmode', 'tel');

		await page.goto('/backups');
		await page.getByLabel('Frecuencia').selectOption('monthly');
		for (const id of ['#backup-day', '#backup-retention']) {
			await expect(page.locator(id)).toHaveAttribute('inputmode', 'numeric');
			await expect(page.locator(id)).toHaveAttribute('autocomplete', 'off');
		}

		await page.goto('/bank-sync');
		await page.getByLabel('Frecuencia').selectOption('monthly');
		for (const id of ['#bank-sync-day', '#bank-sync-lookback', '#bank-sync-retries', '#bank-sync-retry-delay', '#bank-sync-suspend']) {
			await expect(page.locator(id)).toHaveAttribute('inputmode', 'numeric');
			await expect(page.locator(id)).toHaveAttribute('autocomplete', 'off');
		}
	});

	test('a menu stays open when only the height changes and closes when the width changes', async ({ page }) => {
		test.skip(width(page) < 640, 'phone menus are sheets');
		await mockApi(page);
		await page.goto('/clients');
		await page.getByRole('button', { name: 'Más acciones' }).first().click();
		const menu = page.getByRole('menu');
		await expect(menu).toBeVisible();
		const size = page.viewportSize()!;
		await page.setViewportSize({ width: size.width, height: size.height - 120 });
		await page.waitForTimeout(150);
		await expect(menu).toBeVisible();
		await page.setViewportSize({ width: size.width - 40, height: size.height - 120 });
		await expect(menu).toHaveCount(0);
	});

	test('pending settings show on the Settings entry wherever it is, and discarding removes the mark', async ({ page }) => {
		await mockApi(page);
		await page.goto('/settings');
		await page.getByLabel('Nombre o razón social').first().fill('Cambio pendiente C.A.');
		await expect(page.getByTestId('save-bar')).toBeVisible();
		await page.getByRole('link', { name: 'Inicio', exact: true }).first().click();
		await expect(page).toHaveURL(/\/$/);
		if (width(page) < 900) {
			const more = moreButton(page);
			await expect(more).toHaveAccessibleName(/Más.*Cambios sin guardar/);
		}
		const settingsLink = async () => {
			if (width(page) < 900) await moreButton(page).click();
			return page.getByRole('link', { name: /Configuración/ });
		};
		const marked = await settingsLink();
		await expect(marked).toHaveAccessibleName(/Configuración.*Cambios sin guardar/);
		await marked.click();
		await page.getByRole('button', { name: 'Deshacer' }).click();
		await page.getByRole('link', { name: 'Inicio', exact: true }).first().click();
		await expect(await settingsLink()).not.toHaveAccessibleName(/Cambios sin guardar/);
		if (width(page) < 900) await expect(page.getByTestId('more-unsaved-mark')).toHaveCount(0);
	});

	test('the dashboard follows the clock across a month boundary and when the tab shows again', async ({ page }) => {
		await page.clock.install({ time: new Date(2026, 0, 31, 23, 59, 40) });
		await mockApi(page);
		await page.goto('/');
		const chartLabels = page.locator('.chart .slot .month');
		await expect(chartLabels.last()).toHaveText('Ene');
		await page.clock.runFor(30_000);
		await expect(chartLabels.last()).toHaveText('Feb');

		// A tab that was hidden while the day changed: the timer did not run, the visibility event catches up.
		await page.clock.setSystemTime(new Date(2026, 2, 3, 9, 0, 0));
		await page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
		await expect(chartLabels.last()).toHaveText('Mar');
	});
});
