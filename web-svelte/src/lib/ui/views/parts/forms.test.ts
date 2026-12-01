import { describe, expect, it } from 'vitest';
import { defaultSettings } from '#lib/domain';
import { clampRate, deleteTaxMessage, requiredErrors, sameSettings, shortDate } from './forms';

describe('tax form', () => {
	it('keeps the rate between 0 and 100 with two decimals', () => {
		expect(clampRate(16)).toBe(16);
		expect(clampRate(-3)).toBe(0);
		expect(clampRate(130)).toBe(100);
		expect(clampRate(12.345)).toBe(12.35);
		expect(clampRate(Number.NaN)).toBe(0);
	});

	it('mentions the invoices that use a tax before deleting it', () => {
		const t = (key: string, params?: Record<string, string | number>) => `${key}:${JSON.stringify(params ?? {})}`;
		expect(deleteTaxMessage('IVA', 0, t)).toBe('confirm.delete_tax_message:{"name":"IVA"}');
		expect(deleteTaxMessage('IVA', 3, t)).toBe(
			'confirm.delete_tax_message:{"name":"IVA"} confirm.delete_tax_used:{"count":3}'
		);
	});
});

describe('settings form', () => {
	it('detects unsaved changes field by field', () => {
		const saved = defaultSettings();
		expect(sameSettings({ ...saved }, saved)).toBe(true);
		expect(sameSettings({ ...saved, issuerEmail: 'a@b.c' }, saved)).toBe(false);
		expect(sameSettings({ ...saved, theme: 'light' }, saved)).toBe(false);
	});
});

describe('short dates', () => {
	it('shows the day of a server timestamp', () => {
		expect(shortDate('2026-11-21T10:20:30Z')).toBe('21/11/2026');
		expect(shortDate('raro')).toBe('raro');
	});
});

describe('requiredErrors', () => {
	it('flags blank and whitespace-only fields and leaves filled ones out', () => {
		expect(requiredErrors({ name: '', alias: '  ', code: '0102', note: null }, 'required')).toEqual({ name: 'required', alias: 'required', note: 'required' });
	});

	it('is empty when every field has a value', () => {
		expect(requiredErrors({ name: 'Acme' }, 'required')).toEqual({});
	});
});
