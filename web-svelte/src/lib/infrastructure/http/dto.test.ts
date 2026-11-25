import { describe, expect, it } from 'vitest';
import { toRateSuggestion } from './dto';

const base = { available: true, rate: 36.5, source: 'BCV', source_url: 'https://bcv.org.ve', fetched_at: '2026-01-01T00:00:00Z' };

describe('toRateSuggestion', () => {
	it('maps age_seconds and stale', () => {
		expect(toRateSuggestion({ ...base, age_seconds: 240, stale: true })).toEqual({
			available: true,
			rate: 36.5,
			source: 'BCV',
			sourceUrl: 'https://bcv.org.ve',
			fetchedAt: '2026-01-01T00:00:00Z',
			ageSeconds: 240,
			stale: true
		});
	});

	it('passes stale false through', () => {
		expect(toRateSuggestion({ ...base, age_seconds: 0, stale: false })).toMatchObject({ ageSeconds: 0, stale: false });
	});

	it('omits the fields when an older backend does not send them', () => {
		const result = toRateSuggestion(base);
		expect(result).toMatchObject({ available: true, rate: 36.5 });
		expect(result).not.toHaveProperty('ageSeconds');
		expect(result).not.toHaveProperty('stale');
	});

	it('ignores invalid ages', () => {
		expect(toRateSuggestion({ ...base, age_seconds: -1 })).not.toHaveProperty('ageSeconds');
	});
});
