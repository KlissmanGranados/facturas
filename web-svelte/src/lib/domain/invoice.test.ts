import { describe, expect, it } from 'vitest';
import {
	INVOICE_STATUSES,
	billableItems,
	displayTotals,
	needsExchangeRate,
	newInvoice,
	newInvoiceItem,
	parseInvoiceDirection,
	parseInvoiceStatus,
	subtotal,
	taxesTotal,
	total,
	totalIn,
	totalInRateCurrency,
	type Invoice
} from './invoice';
import { roundMoney } from './money';

function priced(currency: [string, string], rate: number, rateCurrency: string, price: number): Invoice {
	return {
		...newInvoice(),
		currencyCode: currency[0],
		currencySymbol: currency[1],
		exchangeRate: rate,
		rateCurrencyCode: rateCurrency,
		items: [{ ...newInvoiceItem(), description: 'x', quantity: 1, unitPrice: price }]
	};
}

describe('invoice', () => {
	it('round-trips status wire values and reads unknown ones as pending', () => {
		for (const status of INVOICE_STATUSES) expect(parseInvoiceStatus(status)).toBe(status);
		expect(INVOICE_STATUSES).toEqual(['PENDIENTE', 'PAGADA', 'ANULADA']);
		expect(parseInvoiceStatus(' pagada ')).toBe('PAGADA');
		expect(parseInvoiceStatus('')).toBe('PENDIENTE');
		expect(parseInvoiceStatus('ARCHIVADA')).toBe('PENDIENTE');
		expect(newInvoice().status).toBe('PENDIENTE');
	});

	it('applies taxes on the subtotal and converts to the rate currency', () => {
		const invoice: Invoice = {
			...newInvoice(),
			items: [
				{ ...newInvoiceItem(), description: 'a', quantity: 2, unitPrice: 50 },
				{ ...newInvoiceItem(), description: 'b', quantity: 1, unitPrice: 100 }
			],
			taxes: [
				{ id: null, taxId: 1, name: 'IVA', rate: 16 },
				{ id: null, taxId: null, name: 'Otro', rate: 1.5 }
			],
			currencyCode: 'USD',
			exchangeRate: 1 / 40,
			rateCurrencyCode: 'VES',
			rateCurrencySymbol: 'Bs'
		};
		expect(subtotal(invoice)).toBe(200);
		expect(taxesTotal(invoice)).toBeCloseTo(35, 9);
		expect(total(invoice)).toBeCloseTo(235, 9);
		expect(totalInRateCurrency(invoice)).toBeCloseTo(9400, 9);
		expect(needsExchangeRate(invoice)).toBe(true);
		expect(needsExchangeRate({ ...invoice, rateCurrencyCode: 'usd' })).toBe(false);
	});

	it('reads the rate as invoice units per one reference unit', () => {
		expect(totalInRateCurrency(priced(['VES', 'Bs'], 36.5, 'USD', 3650))).toBe(100);
		expect(totalInRateCurrency(priced(['EUR', '€'], 0.92, 'USD', 92))).toBe(100);
		expect(totalInRateCurrency(priced(['VES', 'Bs'], 0, 'USD', 10))).toBe(0);
	});

	it('only knows the total in the invoice or rate currency', () => {
		const usdInVes = priced(['USD', '$'], 1 / 40, 'VES', 10);
		expect(totalIn(usdInVes, 'usd')).toBe(10);
		expect(totalIn(usdInVes, 'VES')).toBe(400);
		expect(totalIn(usdInVes, 'EUR')).toBeNull();
	});

	it('converts what is known and keeps the rest apart', () => {
		const invoices = [
			priced(['VES', 'Bs'], 1, 'VES', 100),
			priced(['USD', '$'], 1 / 40, 'VES', 10),
			priced(['EUR', '€'], 1 / 45, 'VES', 2),
			priced(['EUR', '€'], 1 / 45, 'VES', 3)
		];
		expect(displayTotals(invoices, 'VES')).toEqual({ converted: 725, others: [] });
		expect(displayTotals(invoices, 'USD')).toEqual({
			converted: 10,
			others: [
				{ code: 'EUR', symbol: '€', amount: 5 },
				{ code: 'VES', symbol: 'Bs', amount: 100 }
			]
		});
		expect(displayTotals([], 'USD')).toEqual({ converted: 0, others: [] });
	});

	it('ignores code case and rounds like the list', () => {
		const invoices = [
			priced(['EUR', '€'], 1 / 1.1, 'USD', 10),
			priced(['eur', '€'], 1 / 45, 'VES', 2),
			priced(['VES', 'Bs'], 1, 'VES', 100),
			priced(['USD', '$'], 1, 'usd', 3.333)
		];
		const others = (code: string) =>
			displayTotals(invoices, code).others.map((o) => [o.code, o.amount]);
		expect(displayTotals(invoices, 'usd').converted).toBe(14.33);
		expect(others('usd')).toEqual([
			['EUR', 2],
			['VES', 100]
		]);
		expect(displayTotals(invoices, 'EUR').converted).toBe(12);
		expect(others('EUR')).toEqual([
			['USD', 3.33],
			['VES', 100]
		]);
		expect(displayTotals(invoices, 'VES').converted).toBe(190);
		expect(others('VES')).toEqual([
			['EUR', 10],
			['USD', 3.33]
		]);
		const fx = [priced(['USD', '$'], 1 / 36.555, 'VES', 1.01), priced(['USD', '$'], 1 / 36.555, 'VES', 1.01)];
		const listed = fx.reduce((sum, invoice) => sum + (totalIn(invoice, 'VES') ?? 0), 0);
		expect(displayTotals(fx, 'VES').converted).toBe(roundMoney(listed));
	});

	it('bills only lines with a description, trimmed', () => {
		const items = [
			{ ...newInvoiceItem(), description: '  a  ' },
			{ ...newInvoiceItem(), description: '   ' }
		];
		expect(billableItems(items).map((i) => i.description)).toEqual(['a']);
	});
});

describe('invoice direction', () => {
	it('defaults to issued and reads unknown values as issued', () => {
		expect(newInvoice().direction).toBe('issued');
		expect(newInvoice('received').direction).toBe('received');
		expect(parseInvoiceDirection('received')).toBe('received');
		expect(parseInvoiceDirection(' RECEIVED ')).toBe('received');
		expect(parseInvoiceDirection('')).toBe('issued');
		expect(parseInvoiceDirection('nonsense')).toBe('issued');
	});
});
