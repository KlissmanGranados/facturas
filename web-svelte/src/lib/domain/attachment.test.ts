import { describe, expect, it } from 'vitest';
import { EMAIL_ATTACHMENTS_LIMIT_BYTES, emailSendSummary, hasSomethingToSend, type Attachment } from './attachment';

const file = (id: number, fileName: string, sizeBytes: number, sendByEmail: boolean): Attachment => ({
	id,
	invoiceId: 1,
	fileName,
	contentType: '',
	sizeBytes,
	createdAt: '',
	sendByEmail
});

describe('emailSendSummary', () => {
	it('lists only the flagged attachments and adds their sizes', () => {
		const summary = emailSendSummary([file(1, 'a.pdf', 100, true), file(2, 'b.pdf', 500, false), file(3, 'c.png', 200, true)]);
		expect(summary.files.map((f) => f.fileName)).toEqual(['a.pdf', 'c.png']);
		expect(summary.totalBytes).toBe(300);
		expect(summary.overLimit).toBe(false);
	});

	it('is empty when nothing is flagged', () => {
		const summary = emailSendSummary([file(1, 'a.pdf', 100, false)]);
		expect(summary).toEqual({ files: [], totalBytes: 0, overLimit: false });
	});

	it('flags a total above 20 MiB', () => {
		const big = EMAIL_ATTACHMENTS_LIMIT_BYTES;
		expect(emailSendSummary([file(1, 'a', big, true)]).overLimit).toBe(false);
		expect(emailSendSummary([file(1, 'a', big, true), file(2, 'b', 1, true)]).overLimit).toBe(true);
	});
});

describe('hasSomethingToSend', () => {
	it('is true when the note PDF goes, with or without attachments (flag on behaves as before)', () => {
		expect(hasSomethingToSend({ attachPdf: true }, [])).toBe(true);
		expect(hasSomethingToSend({ attachPdf: true }, [file(1, 'a.pdf', 1, false)])).toBe(true);
	});

	it('is true without the PDF when an attachment is flagged', () => {
		expect(hasSomethingToSend({ attachPdf: false }, [file(1, 'a.pdf', 1, false), file(2, 'b.pdf', 1, true)])).toBe(true);
	});

	it('is false without the PDF and without flagged attachments', () => {
		expect(hasSomethingToSend({ attachPdf: false }, [])).toBe(false);
		expect(hasSomethingToSend({ attachPdf: false }, [file(1, 'a.pdf', 1, false)])).toBe(false);
	});
});
