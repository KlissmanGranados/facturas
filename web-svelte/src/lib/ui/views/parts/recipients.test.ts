import { describe, expect, it } from 'vitest';
import { emailRecipientLines } from './recipients';

const t = (key: string, params?: Record<string, string | number>) => `${key}:${params?.list ?? ''}`;

describe('emailRecipientLines', () => {
	it('is empty without CC or BCC', () => {
		expect(emailRecipientLines([], [], t)).toEqual([]);
	});

	it('lists CC and BCC lines when present', () => {
		expect(emailRecipientLines(['a@x.com', 'b@x.com'], ['c@x.com'], t)).toEqual(['invoice_email.confirm_cc:a@x.com, b@x.com', 'invoice_email.confirm_bcc:c@x.com']);
		expect(emailRecipientLines([], ['c@x.com'], t)).toEqual(['invoice_email.confirm_bcc:c@x.com']);
	});
});
