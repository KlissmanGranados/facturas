import { describe, expect, it } from 'vitest';
import { dateIssue, formatIsoDate, maskDateInput, parseDisplayDate } from './date-field';

describe('date field helpers', () => {
	it('masks typed digits into dd/mm/yyyy and ignores the rest', () => {
		expect(maskDateInput('27112026')).toBe('27/11/2026');
		expect(maskDateInput('2')).toBe('2');
		expect(maskDateInput('271')).toBe('27/1');
		expect(maskDateInput('27/11/2026999')).toBe('27/11/2026');
		expect(maskDateInput('ab')).toBe('');
	});

	it('turns the display text into an ISO value', () => {
		expect(parseDisplayDate('27/11/2026')).toBe('2026-11-27');
		expect(parseDisplayDate('27/11/20')).toBeNull();
		expect(parseDisplayDate('31/02/2026')).toBeNull();
		expect(parseDisplayDate('29/02/2024')).toBe('2024-02-29');
	});

	it('shows ISO values as dd/mm/yyyy', () => {
		expect(formatIsoDate('2026-11-27')).toBe('27/11/2026');
		expect(formatIsoDate('')).toBe('');
		expect(formatIsoDate('nope')).toBe('');
	});

	it('validates impossible, empty and out-of-range dates', () => {
		expect(dateIssue('31/02/2026')).toBe('invalid');
		expect(dateIssue('27/11')).toBe('invalid');
		expect(dateIssue('')).toBeNull();
		expect(dateIssue('', { required: true })).toBe('required');
		expect(dateIssue('27/11/2026', { required: true })).toBeNull();
		expect(dateIssue('01/01/2026', { min: '2026-06-01' })).toBe('range');
		expect(dateIssue('01/01/2027', { max: '2026-12-31' })).toBe('range');
		expect(dateIssue('01/06/2026', { min: '2026-06-01', max: '2026-12-31' })).toBeNull();
	});
});
