import { describe, expect, it } from 'vitest';
import { formatRateAge } from './exchange-rate';

describe('formatRateAge', () => {
	it.each([
		[0, 'editor.rate_age_now', 0],
		[59, 'editor.rate_age_now', 0],
		[60, 'editor.rate_age_minutes', 1],
		[240, 'editor.rate_age_minutes', 4],
		[3599, 'editor.rate_age_minutes', 59],
		[3600, 'editor.rate_age_hours', 1],
		[7200, 'editor.rate_age_hours', 2],
		[86_399, 'editor.rate_age_hours', 23],
		[86_400, 'editor.rate_age_days', 1],
		[259_200, 'editor.rate_age_days', 3]
	])('%i s -> %s', (seconds, key, n) => {
		expect(formatRateAge(seconds)).toEqual({ key, params: { n } });
	});

	it('treats negative or invalid ages as just now', () => {
		expect(formatRateAge(-5).key).toBe('editor.rate_age_now');
		expect(formatRateAge(Number.NaN).key).toBe('editor.rate_age_now');
	});
});
