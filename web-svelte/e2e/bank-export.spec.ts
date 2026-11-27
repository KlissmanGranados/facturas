import { expect, test } from '@playwright/test';
import { MOVEMENTS } from './fixtures/data';
import { mockApi } from './fixtures/session';

const BOM = '﻿';

async function csvOf(download: import('@playwright/test').Download): Promise<string> {
	const stream = await download.createReadStream();
	const chunks: Buffer[] = [];
	for await (const chunk of stream) chunks.push(chunk as Buffer);
	return Buffer.concat(chunks).toString('utf8');
}

const lines = (csv: string) => csv.replace(BOM, '').split(/\r?\n/).filter((line) => line.length > 0);

test.beforeEach(async ({ page }) => {
	await mockApi(page);
	await page.goto('/banks');
	if ((page.viewportSize()?.width ?? 0) < 768) await page.getByRole('tab', { name: 'Movimientos' }).click();
	await expect(page.getByText('cliente número 1 por').first()).toBeVisible();
});

test('export selected downloads a BOM CSV with the two chosen rows', async ({ page }) => {
	const boxes = page.getByRole('checkbox', { name: 'Seleccionar fila' });
	await boxes.nth(0).check();
	await boxes.nth(1).check();
	const [download] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: /Exportar seleccionados/ }).click()]);
	const csv = await csvOf(download);
	expect(csv.startsWith(BOM)).toBe(true);
	expect(lines(csv)).toHaveLength(3);
});

test('export all downloads every fixture movement', async ({ page }) => {
	const [download] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Exportar todos' }).click()]);
	const csv = await csvOf(download);
	expect(csv.startsWith(BOM)).toBe(true);
	expect(lines(csv)).toHaveLength(MOVEMENTS.length + 1);
	for (const movement of MOVEMENTS) expect(csv).toContain(movement.reference);
});
