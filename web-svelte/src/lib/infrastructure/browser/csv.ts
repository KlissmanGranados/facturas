import {
	DEFAULT_INVOICE_DIRECTION,
	amountDue,
	itemSubtotal,
	subtotal,
	taxAmount,
	taxesTotal,
	total,
	totalIn,
	withholdingsTotal,
	type Client,
	type Invoice,
	type InvoiceDirection
} from '#lib/domain';

export const UTF8_BOM = '\u{feff}';
const TAX_SEPARATOR = ' | ';
export const LINE_BREAK = '\r\n';

/** Columns before and after the counterparty one, whose header depends on the direction. */
const HEADER_KEYS_BEFORE = ['csv.number', 'csv.date'];
const COUNTERPARTY_KEY: Record<InvoiceDirection, string> = { issued: 'csv.client', received: 'csv.supplier' };
const HEADER_KEYS_AFTER = [
	'csv.document',
	'csv.description',
	'csv.quantity',
	'csv.unit_price',
	'csv.line_subtotal',
	'csv.invoice_subtotal',
	'csv.taxes',
	'csv.taxes_total',
	'csv.invoice_total',
	'csv.withholdings_total',
	'csv.net_due',
	'csv.currency',
	'csv.exchange_rate',
	'csv.rate_currency'
];

export type Translate = (key: string, params?: Record<string, string>) => string;

/** Quotes a field only when it needs it (comma, quote or line break). */
export function field(value: string): string {
	return /[",\r\n]/.test(value) ? `"${value.replaceAll('"', '""')}"` : value;
}

const fixed2 = (value: number) => value.toFixed(2);

/**
 * One row per invoice line (invoice columns repeated), the header in the
 * active language and a UTF-8 BOM so spreadsheets read accents correctly.
 */
export function invoicesCsv(
	invoices: Invoice[],
	clients: Client[],
	displayCode: string,
	t: Translate,
	direction: InvoiceDirection = DEFAULT_INVOICE_DIRECTION
): string {
	const byId = new Map(clients.filter((c) => c.id !== null).map((c) => [c.id as number, c]));
	const header = [
		...[...HEADER_KEYS_BEFORE, COUNTERPARTY_KEY[direction], ...HEADER_KEYS_AFTER].map((key) => t(key)),
		t('csv.total_in', { code: displayCode }),
		t('csv.notes')
	];
	const rows: string[][] = [header];
	for (const invoice of invoices) {
		const client = byId.get(invoice.clientId);
		const base = subtotal(invoice);
		const taxes = invoice.taxes
			.map((tax) => `${tax.name} ${tax.rate}%: ${fixed2(taxAmount(tax, base, invoice.amountsVersion))}`)
			.join(TAX_SEPARATOR);
		const converted = totalIn(invoice, displayCode);
		const invoiceColumns = [
			fixed2(base),
			taxes,
			fixed2(taxesTotal(invoice)),
			fixed2(total(invoice)),
			fixed2(withholdingsTotal(invoice)),
			fixed2(amountDue(invoice)),
			invoice.currencyCode,
			String(invoice.exchangeRate),
			invoice.rateCurrencyCode,
			converted === null ? '' : fixed2(converted)
		];
		const lines =
			invoice.items.length === 0
				? [['', '', '', '']]
				: invoice.items.map((item) => [
						item.description,
						String(item.quantity),
						fixed2(item.unitPrice),
						fixed2(itemSubtotal(item, invoice.amountsVersion))
					]);
		for (const line of lines) {
			rows.push([
				invoice.invoiceNumber,
				invoice.date,
				client?.name ?? '',
				client ? `${client.documentType} ${client.documentNumber}` : '',
				...line,
				...invoiceColumns,
				invoice.notes
			]);
		}
	}
	return UTF8_BOM + rows.map((row) => row.map(field).join(',')).join(LINE_BREAK) + LINE_BREAK;
}
