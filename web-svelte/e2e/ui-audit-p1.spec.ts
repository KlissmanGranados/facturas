import { expect, test, type Page } from '@playwright/test';
import { mockApi } from './fixtures/session';

const json = (body: unknown, status = 200) => ({ status, contentType: 'application/json', body: JSON.stringify(body) });
const serverError = { error: { code: 'internal', message: 'Boom del servidor' } };

/** Registered after mockApi, so it wins over the fixtures. */
async function failRoute(page: Page, glob: string): Promise<void> {
	await page.route(glob, (route) => (route.request().method() === 'GET' ? route.fulfill(json(serverError, 500)) : route.fallback()));
}

function trackWrites(page: Page): string[] {
	const writes: string[] = [];
	page.on('request', (request) => {
		const url = new URL(request.url());
		if (['POST', 'PUT', 'PATCH'].includes(request.method()) && url.pathname.startsWith('/api/v1/accounts/')) writes.push(`${request.method()} ${url.pathname}`);
	});
	return writes;
}

/** Relative luminance contrast of two computed `rgb()` colors. */
function contrast(a: string, b: string): number {
	const channels = (color: string) => (color.match(/[\d.]+/g) ?? []).slice(0, 3).map(Number);
	const luminance = (color: string) => {
		const [r, g, bl] = channels(color).map((value) => {
			const v = value / 255;
			return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
		});
		return 0.2126 * r + 0.7152 * g + 0.0722 * bl;
	};
	const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
	return (hi + 0.05) / (lo + 0.05);
}

const colors = (locator: ReturnType<Page['locator']>) =>
	locator.evaluate((node) => {
		const style = getComputedStyle(node);
		return { color: style.color, background: style.backgroundColor };
	});

test.describe('S1 load errors are not shown as empty data', () => {
	test('dashboard shows an error state, dashes and no empty copy; retry reloads', async ({ page }) => {
		await mockApi(page);
		await failRoute(page, '**/api/v1/accounts/*/clients');
		await page.goto('/');
		const retry = page.getByRole('button', { name: 'Reintentar' });
		await expect(retry).toBeVisible();
		await expect(page.getByTestId('kpi-receivable')).toContainText('—');
		await expect(page.getByTestId('kpi-receivable')).not.toContainText('0,00');
		await expect(page.getByText('Aún no hay notas de cobro')).toHaveCount(0);
		await page.unroute('**/api/v1/accounts/*/clients');
		await retry.click();
		await expect(page.getByRole('button', { name: 'Reintentar' })).toHaveCount(0);
		await expect(page.getByTestId('kpi-receivable')).not.toContainText('—');
	});

	test('a catalog view shows the error state instead of its empty state', async ({ page }) => {
		await mockApi(page);
		await failRoute(page, '**/api/v1/accounts/*/taxes');
		await page.goto('/taxes');
		await expect(page.getByRole('button', { name: 'Reintentar' })).toBeVisible();
		await expect(page.getByText('Aún no hay impuestos')).toHaveCount(0);
	});
});

test.describe('S2 client-side validation', () => {
	async function expectInvalid(page: Page, scope: ReturnType<Page['locator']>, writes: string[]) {
		const invalid = scope.locator('[aria-invalid="true"]').first();
		await expect(invalid).toBeVisible();
		await expect(invalid).toBeFocused();
		const describedBy = await invalid.getAttribute('aria-describedby');
		expect(describedBy).toBeTruthy();
		const message = page.locator(`[id="${describedBy!.split(' ')[0]}"]`);
		await expect(message).toBeVisible();
		expect((await message.innerText()).trim().length).toBeGreaterThan(0);
		expect(writes).toEqual([]);
	}

	const dialogs: { name: string; path: string; open: string; save: string }[] = [
		{ name: 'client dialog', path: '/clients', open: 'Nuevo cliente', save: 'Guardar cliente' },
		{ name: 'tax dialog', path: '/taxes', open: 'Nuevo impuesto', save: 'Guardar impuesto' },
		{ name: 'withholding dialog', path: '/withholdings', open: 'Nueva retención', save: 'Guardar retención' },
		{ name: 'bank account dialog', path: '/banks', open: 'Nueva cuenta bancaria', save: 'Guardar cuenta' }
	];
	for (const dialog of dialogs) {
		test(`${dialog.name} blocks an empty submit, marks the field and focuses it`, async ({ page }) => {
			await mockApi(page);
			const writes = trackWrites(page);
			await page.goto(dialog.path);
			await page.getByRole('button', { name: dialog.open }).first().click();
			const modal = page.getByRole('dialog');
			await expect(modal).toBeVisible();
			// Move focus away from the autofocused field so the focus move is observable.
			await modal.getByRole('button', { name: dialog.save }).click();
			await expectInvalid(page, modal, writes);
			await expect(modal).toBeVisible();
		});
	}

	test('sharing form blocks an empty submit', async ({ page }) => {
		await mockApi(page);
		const writes = trackWrites(page);
		await page.goto('/sharing');
		await page.getByRole('button', { name: 'Dar acceso de lectura' }).click();
		await expectInvalid(page, page.locator('main'), writes);
	});

	test('editor blocks a note without client or lines and focuses the first invalid field', async ({ page }) => {
		await mockApi(page);
		const writes = trackWrites(page);
		await page.goto('/editor');
		await page.getByRole('button', { name: 'Guardar nota' }).locator('visible=true').first().click();
		await expectInvalid(page, page.locator('main'), writes);
		await expect(page.locator('main [aria-invalid="true"]')).toHaveCount(2);
	});

	test('payment note flags the missing supplier reference', async ({ page }) => {
		await mockApi(page);
		const writes = trackWrites(page);
		await page.goto('/editor?direction=received');
		await page.getByRole('button', { name: 'Guardar nota' }).locator('visible=true').first().click();
		await expect(page.locator('#editor-supplier-ref')).toHaveAttribute('aria-invalid', 'true');
		expect(writes).toEqual([]);
	});
});

test('S3 the editor reports a save error once', async ({ page }) => {
	await mockApi(page);
	await page.route('**/api/v1/accounts/*/invoices', (route) => (route.request().method() === 'POST' ? route.fulfill(json(serverError, 500)) : route.fallback()));
	await page.goto('/editor');
	await page.locator('.picker .trigger').click();
	await page.getByRole('option').first().click();
	await page.locator('input[data-line="0"]').fill('Servicio');
	await page.getByRole('button', { name: 'Guardar nota' }).locator('visible=true').first().click();
	await expect(page.getByText('Boom del servidor').first()).toBeVisible();
	await expect(page.getByText('Boom del servidor')).toHaveCount(1);
});

test.describe('S4 toasts clear the mobile bars', () => {
	test('on phones the toast does not overlap the action bar or bottom nav', async ({ page }, info) => {
		test.skip((page.viewportSize()?.width ?? 0) >= 900, 'desktop keeps its placement');
		void info;
		await mockApi(page);
		await failRoute(page, '**/api/v1/accounts/*/clients');
		await page.goto('/editor');
		const toast = page.locator('.toast.error');
		await expect(toast).toBeVisible();
		const t = (await toast.boundingBox())!;
		const bar = (await page.locator('.action-bar').boundingBox())!;
		expect(t.y + t.height).toBeLessThanOrEqual(bar.y + 0.5);
		await page.goto('/banks');
		await page.reload();
		await expect(page.locator('.toast.error')).toBeVisible();
		const t2 = (await page.locator('.toast.error').boundingBox())!;
		const nav = (await page.locator('.bottom-nav-host > *').first().boundingBox())!;
		expect(t2.y + t2.height).toBeLessThanOrEqual(nav.y + 0.5);
	});

	test('on desktop the toast stays at the bottom right', async ({ page }) => {
		test.skip((page.viewportSize()?.width ?? 0) < 900, 'phones only');
		await mockApi(page);
		await failRoute(page, '**/api/v1/accounts/*/clients');
		await page.goto('/banks');
		const toast = page.locator('.toast.error');
		await expect(toast).toBeVisible();
		const box = (await toast.boundingBox())!;
		const viewport = page.viewportSize()!;
		expect(viewport.height - (box.y + box.height)).toBeCloseTo(20, 0);
	});
});

test.describe('S5 not found page', () => {
	test('shows the Spanish 404 with a way home', async ({ page }) => {
		await mockApi(page);
		await page.goto('/no-existe-esta-pagina');
		await expect(page.getByRole('heading', { name: 'Página no encontrada' })).toBeVisible();
		await expect(page.getByText('Not Found')).toHaveCount(0);
		await page.getByRole('link', { name: 'Volver al inicio' }).click();
		await expect(page).toHaveURL(/\/$/);
	});
});

test.describe('S6 admin sections for non-admins', () => {
	for (const path of ['/backups', '/bank-sync', '/users']) {
		test(`${path} explains the missing permission instead of redirecting`, async ({ page }) => {
			await mockApi(page);
			await page.route('**/api/v1/me', (route) => route.fulfill(json({ id: 2, username: 'lector', display_name: 'Lector', role: 'user', created_at: '2025-01-01T00:00:00Z', email: null, email_verified: false, mfa_enabled: false })));
			await page.route('**/api/v1/auth/refresh', (route) => route.fulfill(json({ token: 'e2e-token', expires_at: '2099-01-01T00:00:00Z', user: { id: 2, username: 'lector', display_name: 'Lector', role: 'user', created_at: '2025-01-01T00:00:00Z', email: null, email_verified: false, mfa_enabled: false } })));
			await page.goto(path);
			await expect(page.getByText('No tienes permiso para ver esta sección')).toBeVisible();
			await expect(page).toHaveURL(new RegExp(`${path}$`));
			await expect(page.getByRole('link', { name: 'Volver al inicio' })).toBeVisible();
		});
	}
});

test.describe('S7 danger button contrast', () => {
	for (const theme of ['dark', 'light']) {
		test(`Quitar acceso reaches 4.5:1 in the ${theme} theme`, async ({ page }) => {
			await mockApi(page);
			await page.goto('/sharing');
			const button = page.getByRole('button', { name: 'Quitar acceso' }).first();
			await expect(button).toBeVisible();
			await page.evaluate((mode) => (document.documentElement.dataset.theme = mode), theme);
			const { color, background } = await colors(button);
			expect(contrast(color, background)).toBeGreaterThanOrEqual(4.5);
		});
	}
});

test.describe('S8 active segment count contrast', () => {
	for (const theme of ['dark', 'light']) {
		test(`the active count reaches 4.5:1 in the ${theme} theme`, async ({ page }) => {
			await mockApi(page);
			await page.goto('/invoices');
			const count = page.locator('a.active .count').first();
			await expect(count).toBeVisible();
			await page.evaluate((mode) => (document.documentElement.dataset.theme = mode), theme);
			const { color, background } = await colors(count);
			expect(contrast(color, background)).toBeGreaterThanOrEqual(4.5);
		});
	}
});

test('S9 the active filter chip uses the chip style and is touch sized on mobile', async ({ page }) => {
	await mockApi(page);
	await page.goto('/invoices');
	const phone = (page.viewportSize()?.width ?? 0) < 640;
	const quick = page.locator(phone ? '#filter-quick' : '#filter-number');
	await expect(quick).toBeVisible();
	await quick.fill('zz');
	await quick.press('Enter');
	const chip = page.locator('ul.chips button.chip').first();
	await expect(chip).toBeVisible();
	const style = await chip.evaluate((node) => {
		const own = getComputedStyle(node);
		const parent = getComputedStyle(node.parentElement as Element);
		return { family: own.fontFamily, parentFamily: parent.fontFamily, size: own.fontSize, parentSize: parent.fontSize, radius: own.borderTopLeftRadius, border: own.borderTopWidth };
	});
	expect(style.family).toBe(style.parentFamily);
	expect(style.size).toBe(style.parentSize);
	expect(style.border).toBe('1px');
	expect(parseFloat(style.radius)).toBeGreaterThan(10);
	if ((page.viewportSize()?.width ?? 0) < 900) expect((await chip.boundingBox())!.height).toBeGreaterThanOrEqual(44);
});

/** Switches to the light theme from the header toggle (desktop) or the settings page (phones, which have no header toggle). */
async function goLight(page: Page): Promise<void> {
	if ((page.viewportSize()?.width ?? 0) < 900) {
		await page.goto('/settings');
		await page.getByRole('button', { name: 'Claro' }).click();
	} else {
		await page.goto('/');
		await page.locator('button[aria-label="Usar tema claro"]:visible').click();
	}
}

test.describe('S10 theme toggle', () => {
	test('applies at once, before the server answers', async ({ page }) => {
		await mockApi(page);
		let release!: () => void;
		const gate = new Promise<void>((resolve) => (release = resolve));
		await page.route('**/api/v1/accounts/*/settings', async (route) => {
			if (route.request().method() === 'PUT') {
				await gate;
				return route.fulfill(json({ ...route.request().postDataJSON() }));
			}
			return route.fallback();
		});
		await goLight(page);
		await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
		release();
	});

	test('keeps the local choice and warns when the sync fails', async ({ page }) => {
		await mockApi(page);
		await page.route('**/api/v1/accounts/*/settings', (route) => (route.request().method() === 'PUT' ? route.fulfill(json(serverError, 500)) : route.fallback()));
		await goLight(page);
		await expect(page.locator('.toast.error')).toBeVisible();
		await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
	});
});
