export interface Attachment {
	id: number;
	invoiceId: number;
	fileName: string;
	contentType: string;
	sizeBytes: number;
	createdAt: string;
}
