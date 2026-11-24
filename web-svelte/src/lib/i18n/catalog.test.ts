import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { CATALOGS, fill, text } from './catalog';

const SRC = join(__dirname, '..', '..');

function sources(dir: string): string[] {
	return readdirSync(dir).flatMap((name) => {
		const path = join(dir, name);
		if (statSync(path).isDirectory()) return sources(path);
		return /\.(svelte|ts)$/.test(name) && !name.endsWith('.test.ts') ? [path] : [];
	});
}

describe('i18n catalogs', () => {
	it('have the same keys in both languages', () => {
		expect(Object.keys(CATALOGS.en).sort()).toEqual(Object.keys(CATALOGS.es).sort());
	});

	it('fill placeholders and fall back to the key', () => {
		expect(fill('Factura {number} creada', { number: '0001' })).toBe('Factura 0001 creada');
		expect(text('en', 'nav.home')).toBe('Home');
		expect(text('es', 'missing.key')).toBe('missing.key');
	});

	it('know every literal key used by the source code', () => {
		const used = new Set<string>();
		for (const file of sources(SRC)) {
			const code = readFileSync(file, 'utf8');
			for (const match of code.matchAll(/\bt\(\s*'([a-z_]+(?:\.[a-z0-9_]*)+)'/g)) used.add(match[1]);
		}
		const missing = [...used].filter((key) => !(key in CATALOGS.es));
		expect(missing).toEqual([]);
	});
});
