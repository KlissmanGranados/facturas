import { describe, expect, it } from 'vitest';
import { MAX_RECIPIENTS, parseRecipients } from './recipients';

describe('parseRecipients', () => {
	it('splits on commas, semicolons, whitespace and newlines and trims', () => {
		const result = parseRecipients(' a@x.com, b@x.com;c@x.com\n d@x.com\te@x.com ');
		expect(result.list).toEqual(['a@x.com', 'b@x.com', 'c@x.com', 'd@x.com', 'e@x.com']);
		expect(result.invalid).toEqual([]);
		expect(result.tooMany).toBe(false);
	});

	it('is empty for blank text', () => {
		expect(parseRecipients('  ,; \n')).toEqual({ list: [], invalid: [], tooMany: false });
	});

	it('dedupes case-insensitively keeping the first spelling', () => {
		expect(parseRecipients('A@x.com a@X.com b@x.com').list).toEqual(['A@x.com', 'b@x.com']);
	});

	it('reports the invalid entries and keeps only valid ones in the list', () => {
		const result = parseRecipients('a@x.com, nope, b@x');
		expect(result.list).toEqual(['a@x.com']);
		expect(result.invalid).toEqual(['nope', 'b@x']);
	});

	it('flags more than ten', () => {
		const many = Array.from({ length: MAX_RECIPIENTS + 1 }, (_, i) => `u${i}@x.com`).join(',');
		const result = parseRecipients(many);
		expect(result.tooMany).toBe(true);
		expect(result.list).toHaveLength(MAX_RECIPIENTS + 1);
		expect(parseRecipients(many.split(',').slice(0, MAX_RECIPIENTS).join(',')).tooMany).toBe(false);
	});
});
