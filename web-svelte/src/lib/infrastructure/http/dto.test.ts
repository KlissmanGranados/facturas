import { describe, expect, it } from 'vitest';
import { toAttachment, toInvoice, toRateSuggestion } from './dto';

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

describe('toAttachment', () => {
	it('maps send_by_email and defaults to false when missing', () => {
		const dto = { id: 1, invoice_id: 2, file_name: 'a.pdf' };
		expect(toAttachment(dto).sendByEmail).toBe(false);
		expect(toAttachment({ ...dto, send_by_email: true }).sendByEmail).toBe(true);
	});
});

describe('toInvoice email recipients', () => {
	const invoice = { id: 1, invoice_number: '1', date: '2026-01-01', client_id: 1, currency_code: 'USD', exchange_rate: 1, rate_currency_code: 'USD' };

	it('maps email_cc and email_bcc', () => {
		expect(toInvoice({ ...invoice, email_cc: ['a@x.com'], email_bcc: ['b@x.com'] })).toMatchObject({ emailCc: ['a@x.com'], emailBcc: ['b@x.com'] });
	});

	it('defaults both to empty lists', () => {
		expect(toInvoice(invoice)).toMatchObject({ emailCc: [], emailBcc: [] });
	});
});
