import { expect, test, type Locator, type Page } from '@playwright/test';
import { mockApi } from './fixtures/session';

const EMOJI = /[\u{1F300}-\u{1FAFF}\u{2600}-\u{27BF}\u{2B00}-\u{2BFF}\u{23E9}-\u{23FF}\u{25B6}\u{25C0}\u{21BA}\u{2B07}\u{2139}\u{26A0}\u{1F5D9}]/u;

test.beforeEach(async ({ page }) => {
	await mockApi(page);
});

async function expectHitArea(locator: Locator, label: string) {
	const count = await locator.count();
	expect(count, `${label}: nothing to measure`).toBeGreaterThan(0);
	for (let i = 0; i < count; i++) {
		const box = (await locator.nth(i).boundingBox())!;
		expect(box.width, `${label} #${i} width`).toBeGreaterThanOrEqual(39.5);
		expect(box.height, `${label} #${i} height`).toBeGreaterThanOrEqual(39.5);
	}
}

async function expectNoEmoji(page: Page) {
	const texts = await page.locator('button:visible, nav a:visible, .btn:visible, .empty-state:visible, .stat:visible, .section-title:visible').allInnerTexts();
	for (const text of texts) expect(text, `emoji in "${text}"`).not.toMatch(EMOJI);
}

test.describe('icons', () => {
	for (const route of ['/', '/invoices', '/clients', '/banks', '/editor', '/settings']) {
		test(`${route} renders svg icons and no emoji glyphs`, async ({ page }) => {
			await page.goto(route);
			await page.waitForLoadState('networkidle');
			await expect(page.locator('svg.icon-svg').first()).toBeAttached();
			const svgs = page.locator('svg.icon-svg');
			const total = await svgs.count();
			for (let i = 0; i < total; i++) {
				await expect(svgs.nth(i)).toHaveAttribute('stroke', 'currentColor');
				await expect(svgs.nth(i)).toHaveAttribute('aria-hidden', 'true');
			}
			await expectNoEmoji(page);
			if (route === '/banks' && (await page.locator('#banks-tab-accounts').count()) > 0) {
				for (const tab of ['accounts', 'imports', 'movements']) {
					await page.locator(`#banks-tab-${tab}`).click();
					await expectNoEmoji(page);
				}
			}
		});
	}
});

test.describe('touch targets on phones', () => {
	test.beforeEach(({ viewport }) => {
		test.skip((viewport?.width ?? 0) >= 900, 'touch sizing is a <900px feature');
	});

	test('invoice list checkboxes and number links are at least 40px', async ({ page }) => {
		await page.goto('/invoices');
		await page.waitForLoadState('networkidle');
		// Phone cards have no permanent checkbox (audit 1.3): selection starts with the "Seleccionar" button.
		if ((page.viewportSize()?.width ?? 0) < 640) await page.getByTestId('selection-start').click();
		await expectHitArea(page.locator('label.check:visible'), 'checkbox');
		await expectHitArea(page.locator('button.btn-link:visible', { hasText: /\S/ }), 'invoice link');
	});

	test('dashboard invoice links and see-all links are at least 40px', async ({ page }) => {
		await page.goto('/');
		await page.waitForLoadState('networkidle');
		await expectHitArea(page.locator('button.btn-link:visible'), 'dashboard link');
	});

	test('bottom nav labels are at least 12px', async ({ page }) => {
		await page.goto('/invoices');
		await expect(page.locator('nav.bottom-nav .label').first()).toBeVisible();
		const sizes = await page.locator('nav.bottom-nav .label').evaluateAll((nodes) => nodes.map((n) => parseFloat(getComputedStyle(n).fontSize)));
		expect(sizes.length).toBeGreaterThan(0);
		for (const size of sizes) expect(size).toBeGreaterThanOrEqual(12);
	});
});

test('the header carries the app title on every width', async ({ page, viewport }) => {
	await page.goto('/');
	const mobile = (viewport?.width ?? 0) < 900;
	const header = page.locator(mobile ? 'header.nav-mobile' : 'header.nav-desktop');
	await expect(header).toBeVisible();
	await expect(header.getByText('Facturador', { exact: true })).toBeVisible();
	if (mobile) await expect(header).not.toContainText('Mi cuenta');
});
