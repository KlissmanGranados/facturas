import { expect, test, type Page } from '@playwright/test';
import * as data from './fixtures/data';
import { mockApi, type Recorded } from './fixtures/session';
import type { Note } from './fixtures/invoice-pages';

/** More than two pages and a half of issued notes, a few received ones, some voided and some paid. */
const COUNT = 137;
const pad = (n: number) => String(n).padStart(3, '0');
const issued = (n: number): Note & { notes: string } => ({
	id: n,
	direction: 'issued',
	invoice_number: `F-${pad(n)}`,
	notes: '',
	// One note per day: the newest has the highest id, so the default order is the id descending.
	date: new Date(Date.UTC(2026, 0, 1 + n)).toISOString().slice(0, 10),
	client_id: (n % 8) + 1,
	currency_code: 'VES',
	currency_symbol: 'Bs.',
	exchange_rate: 1,
	rate_currency_code: 'VES',
	items: [{ quantity: 1, unit_price: ((n * 37) % 997) + 10 }],
	taxes: [],
	withholdings: [],
	status: n % 10 === 0 ? 'ANULADA' : n % 3 === 0 ? 'PAGADA' : 'PENDIENTE'
});
const ISSUED = Array.from({ length: COUNT }, (_, index) => issued(index + 1));
const RECEIVED: Note[] = [1, 2, 3].map((n) => ({ ...issued(1000 + n), direction: 'received', invoice_number: `0000${n}`, client_id: n, status: 'PENDIENTE' }));
const NOTES = [...ISSUED, ...RECEIVED];

const price = (note: Note) => note.items![0].unit_price;
const bs = (value: number) => {
	const [whole, cents] = value.toFixed(2).split('.');
	return `Bs. ${whole.replace(/\B(?=(\d{3})+(?!\d))/g, '.')},${cents}`;
};
const names = (id: number | undefined) => data.CLIENTS.find((client) => client.id === id)!.name;

let requests: Recorded[] = [];

test.beforeEach(async ({ page }) => {
	// The browser's date is fixed so the month of the summary is known.
	await page.clock.setFixedTime(new Date(2026, 4, 15, 10, 0, 0));
	requests = await mockApi(page, { invoices: NOTES });
});

test.afterEach(() => {
	// The web reads pages and the summary: the bare-array list is never requested.
	expect(requests.filter((request) => /^\/accounts\/\d+\/invoices$/.test(request.path))).toEqual([]);
});

const rows = (page: Page) => page.locator('tbody tr, ul.cards > li');
const pagesRead = () => requests.filter((request) => request.path.endsWith('/invoices/page'));
const lastPageRead = () => pagesRead().at(-1)!.query;
const wide = (width: number | undefined) => (width ?? 0) >= 640;

async function openList(page: Page) {
	await page.goto('/invoices');
	await expect(rows(page)).toHaveCount(25);
}

test('the first page shows 25 notes and the range of the whole set', async ({ page }) => {
	await openList(page);
	await expect(page.getByText(`Mostrando 1–25 de ${COUNT}`)).toBeVisible();
	await expect(page.getByTestId('invoice-count')).toHaveText(String(COUNT));
	expect(pagesRead()).toHaveLength(1);
	expect(Object.fromEntries(lastPageRead())).toEqual({ page: '1', page_size: '25', sort: 'date_desc' });
	// The newest note first: the default order is the server's.
	await expect(rows(page).first()).toContainText(`F-${pad(COUNT)}`);
});

test('next, last and first work by pointer', async ({ page }) => {
	await openList(page);
	await page.getByTestId('page-next').click();
	await expect(page.getByText(`Mostrando 26–50 de ${COUNT}`)).toBeVisible();
	await expect(rows(page).first()).toContainText(`F-${pad(COUNT - 25)}`);
	expect(lastPageRead().get('page')).toBe('2');
	await page.getByTestId('page-last').click();
	await expect(page.getByText(`Mostrando 126–${COUNT} de ${COUNT}`)).toBeVisible();
	await expect(rows(page)).toHaveCount(COUNT - 125);
	await expect(page.getByTestId('page-next')).toBeDisabled();
	await expect(page.getByTestId('page-last')).toBeDisabled();
	await page.getByTestId('page-previous').click();
	await expect(page.getByText('Mostrando 101–125 de 137')).toBeVisible();
	await page.getByTestId('page-first').click();
	await expect(page.getByText(`Mostrando 1–25 de ${COUNT}`)).toBeVisible();
	await expect(page.getByTestId('page-previous')).toBeDisabled();
});

test('next, last and first work by keyboard', async ({ page }) => {
	await openList(page);
	const next = page.getByTestId('page-next');
	await next.focus();
	await page.keyboard.press('Enter');
	await expect(page.getByText(`Mostrando 26–50 de ${COUNT}`)).toBeVisible();
	await expect(next).toBeFocused();
	// The last-page button is the next stop of Tab, and Space activates it.
	await page.keyboard.press('Tab');
	await expect(page.getByTestId('page-last')).toBeFocused();
	await page.keyboard.press('Space');
	await expect(page.getByText(`Mostrando 126–${COUNT} de ${COUNT}`)).toBeVisible();
	const first = page.getByTestId('page-first');
	await first.focus();
	await page.keyboard.press('Enter');
	await expect(page.getByText(`Mostrando 1–25 de ${COUNT}`)).toBeVisible();
});

test('the paging control is reachable and nothing overflows horizontally', async ({ page, viewport }) => {
	await openList(page);
	const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
	expect(overflow).toBeLessThanOrEqual(0);
	for (const id of ['page-first', 'page-previous', 'page-next', 'page-last']) {
		const box = (await page.getByTestId(id).boundingBox())!;
		expect(box.x).toBeGreaterThanOrEqual(0);
		expect(box.x + box.width).toBeLessThanOrEqual(viewport!.width);
		// A thumb-sized target on touch screens.
		if (!wide(viewport?.width)) expect(box.height).toBeGreaterThanOrEqual(40);
	}
	await page.getByTestId('page-last').scrollIntoViewIfNeeded();
	await page.getByTestId('page-last').click();
	await expect(page.getByText(`Mostrando 126–${COUNT} de ${COUNT}`)).toBeVisible();
	expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(0);
});

test.describe('ordering (table headers)', () => {
	test.beforeEach(({ viewport }) => {
		test.skip(!wide(viewport?.width), 'phone cards have no column headers');
	});

	test('ordering by total reorders the whole set, across pages, and returns to page 1', async ({ page }) => {
		await openList(page);
		await page.getByTestId('page-next').click();
		await expect(page.getByText('Mostrando 26–50')).toBeVisible();
		await page.getByTestId('sort-total').click();
		await expect(page.getByText(`Mostrando 1–25 de ${COUNT}`)).toBeVisible();
		expect(Object.fromEntries(lastPageRead())).toMatchObject({ page: '1', sort: 'total_asc' });
		const byTotal = [...ISSUED].sort((a, b) => price(a) - price(b) || b.id - a.id);
		await expect(rows(page).first()).toContainText(byTotal[0].invoice_number!);
		await page.getByTestId('page-last').click();
		await expect(page.getByText(`Mostrando 126–${COUNT}`)).toBeVisible();
		await expect(rows(page).last()).toContainText(byTotal.at(-1)!.invoice_number!);
		await page.getByTestId('sort-total').click();
		expect(lastPageRead().get('sort')).toBe('total_desc');
		await expect(page.getByText(`Mostrando 1–25 de ${COUNT}`)).toBeVisible();
		await expect(rows(page).first()).toContainText(byTotal.at(-1)!.invoice_number!);
	});

	test('ordering by client groups the notes of a client, newest first inside it', async ({ page }) => {
		await openList(page);
		await page.getByTestId('sort-client').click();
		expect(lastPageRead().get('sort')).toBe('client_asc');
		const first = [...data.CLIENTS].sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: 'base' }))[0];
		const mine = ISSUED.filter((note) => note.client_id === first.id).sort((a, b) => b.id - a.id);
		await expect(rows(page).first()).toContainText(mine[0].invoice_number!);
		await expect(rows(page).nth(1)).toContainText(mine[1].invoice_number!);
		// Descending keeps the ties newest first: only the order of the clients flips.
		await page.getByTestId('sort-client').click();
		expect(lastPageRead().get('sort')).toBe('client_desc');
		const lastClient = [...data.CLIENTS].sort((a, b) => b.name.localeCompare(a.name, undefined, { numeric: true, sensitivity: 'base' }))[0];
		const theirs = ISSUED.filter((note) => note.client_id === lastClient.id).sort((a, b) => b.id - a.id);
		await expect(rows(page).first()).toContainText(theirs[0].invoice_number!);
		await expect(rows(page).nth(1)).toContainText(theirs[1].invoice_number!);
		expect(names(lastClient.id)).not.toBe(names(first.id));
	});
});

test('a filter narrows the count and the header totals, and returns to page 1', async ({ page, viewport }) => {
	await openList(page);
	const total = ISSUED.filter((note) => note.status !== 'ANULADA').length;
	expect(total).toBeLessThan(COUNT);
	await page.getByTestId('page-next').click();
	await expect(page.getByText('Mostrando 26–50')).toBeVisible();
	const field = page.locator(wide(viewport?.width) ? '#filter-number' : '#filter-quick');
	await field.fill('-12');
	await field.press('Enter');
	// the numbers containing «-12».
	const matching = ISSUED.filter((note) => note.invoice_number!.includes('-12'));
	await expect(page.getByTestId('invoice-count')).toHaveText(String(matching.length));
	await expect(rows(page)).toHaveCount(matching.length);
	expect(Object.fromEntries(lastPageRead())).toMatchObject({ page: '1', number: '-12' });
	// Voided notes are in the header sum, as the list always showed them.
	const sum = matching.reduce((acc, note) => acc + price(note), 0);
	await expect(page.locator('section.card .head .row', { hasText: 'Suma (' }).first()).toContainText(bs(sum));
	await expect(page.getByTestId('page-next')).toHaveCount(0);
});

test('select all then export sends the ids of every page', async ({ page, viewport }) => {
	test.skip(!wide(viewport?.width), 'phone cards select one by one, with no select-all');
	let body: { invoice_ids: number[] } | null = null;
	await page.route('**/api/v1/accounts/*/invoices/export', (route) => {
		body = route.request().postDataJSON();
		return route.fulfill({ status: 202, contentType: 'application/json', body: JSON.stringify({ id: 1, status: 'processing', invoice_count: COUNT }) });
	});
	await openList(page);
	await page.getByRole('checkbox', { name: 'Seleccionar todas / ninguna' }).check();
	await page.getByTestId('page-next').click();
	await expect(page.getByText('Mostrando 26–50')).toBeVisible();
	// The selection survived the page change.
	await expect(page.getByRole('region', { name: new RegExp(`${COUNT} seleccionada`) })).toBeVisible();
	await page.getByRole('button', { name: /Exportar/ }).click();
	await expect.poll(() => body?.invoice_ids.length).toBe(COUNT);
	expect([...body!.invoice_ids].sort((a, b) => a - b)).toEqual(ISSUED.map((note) => note.id));
});

test('opening a note from page 2 and going back returns to page 2, without reading the page again', async ({ page }) => {
	await openList(page);
	await page.getByTestId('page-next').click();
	await expect(page.getByText('Mostrando 26–50')).toBeVisible();
	const target = `F-${pad(COUNT - 25)}`;
	const row = rows(page).first();
	await expect(row).toContainText(target);
	// A menu closes when the page scrolls under it, so the user has the row in the middle of the screen first.
	await row.evaluate((element) => element.scrollIntoView({ block: 'center' }));
	await row.getByRole('button', { name: 'Más acciones' }).click();
	await page.getByRole('menuitem', { name: /Editar/ }).click();
	await expect(page).toHaveURL(/\/editor/);
	const reads = pagesRead().length;
	await page.goBack();
	await expect(page).toHaveURL(/\/invoices$/);
	await expect(page.getByText(`Mostrando 26–50 de ${COUNT}`)).toBeVisible();
	await expect(rows(page).filter({ hasText: target })).toHaveCount(1);
	expect(pagesRead()).toHaveLength(reads);
});

test('the dashboard shows the figures of the summary with one summary request and no list', async ({ page }) => {
	await page.goto('/');
	const receivable = page.getByTestId('kpi-receivable');
	const live = ISSUED.filter((note) => note.status !== 'ANULADA');
	const month = live.filter((note) => note.date!.startsWith('2026-05'));
	await expect(receivable).toContainText(`Facturado total: ${bs(live.reduce((acc, note) => acc + price(note), 0))}`);
	await expect(receivable).toContainText(`Notas de cobro del mes: ${month.length}`);
	await expect(page.getByTestId('kpi-payable')).toContainText(`Recibido total: ${bs(RECEIVED.reduce((acc, note) => acc + price(note), 0))}`);
	await expect(page.getByTestId('chart-bar')).toHaveCount(12);
	// The six most recent notes of both directions, from the summary.
	const recent = [...NOTES].sort((a, b) => b.date!.localeCompare(a.date!) || b.id - a.id).slice(0, 6);
	await expect(page.getByTestId('recent-see-all')).toBeVisible();
	for (const note of recent) await expect(page.getByText(note.invoice_number!).first()).toBeVisible();
	const summaries = requests.filter((request) => request.path.endsWith('/invoices/summary'));
	expect(summaries).toHaveLength(1);
	expect(Object.fromEntries(summaries[0].query)).toEqual({ display_currency: 'VES', today: '2026-05-15' });
	expect(pagesRead()).toEqual([]);
});

test('export all on the dashboard sends the ids of an unfiltered first page', async ({ page }) => {
	let body: { invoice_ids: number[]; direction?: string } | null = null;
	await page.route('**/api/v1/accounts/*/invoices/export', (route) => {
		body = route.request().postDataJSON();
		return route.fulfill({ status: 202, contentType: 'application/json', body: JSON.stringify({ id: 1, status: 'processing' }) });
	});
	await page.goto('/');
	await page.getByRole('button', { name: /Exportar cobros/ }).first().click();
	await expect.poll(() => body?.invoice_ids.length).toBe(COUNT);
	const first = pagesRead().at(-1)!.query;
	expect(first.get('page')).toBe('1');
	expect(first.get('number')).toBeNull();
});

test.describe('a set longer than the id cap', () => {
	const MANY = Array.from({ length: 600 }, (_, index) => issued(index + 1));

	test.beforeEach(async ({ page, viewport }) => {
		test.skip(!wide(viewport?.width), 'phone cards select one by one');
		requests = await mockApi(page, { invoices: MANY });
	});

	test('a row past the 500th id can be ticked and stays ticked across pages; select all takes the 500 ids', async ({ page }) => {
		await page.goto('/invoices');
		await expect(rows(page)).toHaveCount(25);
		await expect(page.getByTestId('invoice-count')).toHaveText('600');
		await expect(page.getByTestId('ids-truncated')).toContainText('500 de 600');
		await page.getByTestId('page-last').click();
		await expect(page.getByText('Mostrando 576–600 de 600')).toBeVisible();
		// The oldest notes are past the 500 ids of the default order.
		const row = rows(page).last();
		await row.getByRole('checkbox').check();
		await expect(row.getByRole('checkbox')).toBeChecked();
		await page.getByTestId('page-previous').click();
		await expect(page.getByText('Mostrando 551–575 de 600')).toBeVisible();
		await page.getByTestId('page-last').click();
		await expect(rows(page).last().getByRole('checkbox')).toBeChecked();
		await expect(page.getByRole('region', { name: /1 seleccionada/ })).toBeVisible();
		await rows(page).last().getByRole('checkbox').uncheck();
		await expect(page.getByRole('region', { name: /seleccionada/ })).toHaveCount(0);

		let body: { invoice_ids: number[] } | null = null;
		await page.route('**/api/v1/accounts/*/invoices/export', (route) => {
			body = route.request().postDataJSON();
			return route.fulfill({ status: 202, contentType: 'application/json', body: JSON.stringify({ id: 1, status: 'processing' }) });
		});
		await page.getByRole('checkbox', { name: 'Seleccionar todas / ninguna' }).check();
		await page.getByRole('button', { name: /Exportar/ }).click();
		await expect.poll(() => body?.invoice_ids.length).toBe(500);
	});
});

test('a dashboard opened after midnight reads the summary for the new day', async ({ page }) => {
	await page.clock.setFixedTime(new Date(2026, 4, 31, 23, 0, 0));
	await page.goto('/invoices');
	await expect(rows(page)).toHaveCount(25);
	const summaries = () => requests.filter((request) => request.path.endsWith('/invoices/summary'));
	expect(summaries().at(-1)!.query.get('today')).toBe('2026-05-31');
	// The tab stays on the list while the day rolls over; the dashboard is not mounted, so nothing watches the clock.
	await page.clock.setFixedTime(new Date(2026, 5, 1, 12, 0, 0));
	await page.getByRole('link', { name: 'Inicio' }).filter({ visible: true }).first().click();
	await expect(page.getByTestId('kpi-receivable')).toBeVisible();
	await expect.poll(() => summaries().at(-1)!.query.get('today')).toBe('2026-06-01');
	expect(summaries()).toHaveLength(2);
});
