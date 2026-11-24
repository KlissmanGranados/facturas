export interface InvoiceFilter {
	invoiceNumber: string;
	clientDocument: string;
	dateFrom: string;
	dateTo: string;
}

export function emptyFilter(): InvoiceFilter {
	return { invoiceNumber: '', clientDocument: '', dateFrom: '', dateTo: '' };
}

export function isFilterActive(filter: InvoiceFilter): boolean {
	return [filter.invoiceNumber, filter.clientDocument, filter.dateFrom, filter.dateTo].some(
		(value) => value.trim() !== ''
	);
}
