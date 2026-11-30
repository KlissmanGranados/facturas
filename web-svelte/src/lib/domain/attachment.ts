export interface Attachment {
	id: number;
	invoiceId: number;
	fileName: string;
	contentType: string;
	sizeBytes: number;
	createdAt: string;
	/** Goes out with the invoice when it is emailed. */
	sendByEmail: boolean;
}

/** Total of the attachments the server accepts in one email (20 MiB). */
export const EMAIL_ATTACHMENTS_LIMIT_BYTES = 20 * 1024 * 1024;

export interface EmailSendSummary {
	files: Attachment[];
	totalBytes: number;
	overLimit: boolean;
}

/** What the manual send adds to the invoice PDF: the flagged attachments and their size. */
export function emailSendSummary(attachments: readonly Attachment[]): EmailSendSummary {
	const files = attachments.filter((attachment) => attachment.sendByEmail);
	const totalBytes = files.reduce((sum, attachment) => sum + attachment.sizeBytes, 0);
	return { files, totalBytes, overLimit: totalBytes > EMAIL_ATTACHMENTS_LIMIT_BYTES };
}

/** An email needs the note PDF or at least one flagged attachment; with neither there is nothing to send. */
export function hasSomethingToSend(invoice: { attachPdf: boolean }, attachments: readonly Attachment[]): boolean {
	return invoice.attachPdf || attachments.some((attachment) => attachment.sendByEmail);
}
