import { describe, expect, it } from 'vitest';
import {
	INVOICE_STATUSES,
	billableItems,
	emailAction,
	isUnsent,
	isEmailUnconfirmed,
	noEmail,
	displayTotals,
	needsExchangeRate,
	newInvoice,
	newInvoiceItem,
	parseEmailMode,
	parseInvoiceDirection,
	parseInvoiceStatus,
	subtotal,
	taxesTotal,
	total,
	totalIn,
	totalInRateCurrency,
	amountDue,
	amountDueIn,
	amountDueInRateCurrency,
	withholdingsTotal,
	withholdingsWithUnavailableCurrency,
	type Invoice
} from './invoice';
import { roundMoney } from './money';
import { subtrahendConverted } from './withholding';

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

describe('emailAction', () => {
	const issued = (patch: Partial<ReturnType<typeof newInvoice>> = {}) => ({ ...newInvoice('issued'), id: 5, ...patch });

	it('offers the button for a saved, issued, non-voided invoice with a billing email', () => {
		expect(emailAction(issued(), 'a@b.co', true)).toBe('ready');
	});

	it('explains the missing billing email instead of hiding the button', () => {
		expect(emailAction(issued(), '  ', true)).toBe('no_billing_email');
	});

	it('hides it for received, voided, unsaved invoices and for readers', () => {
		expect(emailAction({ ...newInvoice('received'), id: 5 }, 'a@b.co', true)).toBe('hidden');
		expect(emailAction(issued({ status: 'ANULADA' }), 'a@b.co', true)).toBe('hidden');
		expect(emailAction(newInvoice('issued'), 'a@b.co', true)).toBe('hidden');
		expect(emailAction(issued(), 'a@b.co', false)).toBe('hidden');
	});

	it('shows the outcome once sent, even to readers, and keeps offering a retry after a failure', () => {
		const sent = issued({ email: { sentAt: '2026-11-26T10:00:00Z', sentTo: 'a@b.co', mode: 'automatic', error: null, emailedVia: null, emailedTemplate: null, unconfirmed: false } });
		expect(emailAction(sent, '', false)).toBe('sent');
		expect(emailAction(issued({ email: { sentAt: null, sentTo: null, mode: null, error: 'boom', emailedVia: null, emailedTemplate: null, unconfirmed: false } }), 'a@b.co', true)).toBe('ready');
	});

	it('answers unconfirmed for an unsent invoice whose earlier attempt may have been delivered', () => {
		const unconfirmed = issued({ email: { ...noEmail(), unconfirmed: true } });
		expect(emailAction(unconfirmed, 'a@b.co', true)).toBe('unconfirmed');
		// A failed attempt without the flag stays a plain retry, and the other answers do not change.
		expect(emailAction(issued({ email: { ...noEmail(), error: 'boom' } }), 'a@b.co', true)).toBe('ready');
		expect(emailAction(unconfirmed, '  ', true)).toBe('no_billing_email');
		expect(emailAction(unconfirmed, 'a@b.co', false)).toBe('hidden');
		expect(emailAction({ ...unconfirmed, status: 'ANULADA' }, 'a@b.co', true)).toBe('hidden');
		expect(emailAction({ ...unconfirmed, email: { ...unconfirmed.email, sentAt: '2026-11-26T10:00:00Z' } }, 'a@b.co', true)).toBe('sent');
	});

	it('reads unknown modes as none', () => {
		expect(parseEmailMode('manual')).toBe('manual');
		expect(parseEmailMode('automatic')).toBe('automatic');
		expect(parseEmailMode('x')).toBeNull();
		expect(parseEmailMode(null)).toBeNull();
	});
});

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
				{ id: null, taxId: 1, key: 't1', name: 'IVA', rate: 16 },
				{ id: null, taxId: null, key: 't2', name: 'Otro', rate: 1.5 }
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
		expect(displayTotals(fx, 'VES').converted).toBe(roundMoney(1, listed));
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

describe('withholdings and net due', () => {
	const withheld: Invoice = {
		...priced(['VES', 'Bs'], 40, 'USD', 1000),
		taxes: [{ id: null, taxId: 1, key: 't1', name: 'IVA', rate: 16 }],
		withholdings: [
			{ id: null, withholdingId: 1, name: 'Ret. IVA', rate: 75, base: 'taxes' },
			{ id: null, withholdingId: 2, name: 'Ret. ISLR', rate: 2, base: 'subtotal' }
		]
	};

	it('computes each withholding on its base and rounds the sum', () => {
		expect(withholdingsTotal(withheld)).toBe(140); // 75% of 160 + 2% of 1000
	});

	it('keeps total and subtracts the withholdings for the amount due', () => {
		expect(total(withheld)).toBe(1160);
		expect(amountDue(withheld)).toBe(1020);
		expect(amountDueInRateCurrency(withheld)).toBe(25.5);
	});

	it('without withholdings the amount due is the total', () => {
		const plain = priced(['USD', '$'], 1, 'USD', 10);
		expect(withholdingsTotal(plain)).toBe(0);
		expect(amountDue(plain)).toBe(total(plain));
	});

	it('balances use the net due', () => {
		expect(amountDueIn(withheld, 'VES')).toBe(1020);
		expect(amountDueIn(withheld, 'USD')).toBe(25.5);
		expect(amountDueIn(withheld, 'EUR')).toBeNull();
		const totals = displayTotals([withheld, priced(['VES', 'Bs'], 1, 'VES', 100)], 'VES');
		expect(totals.converted).toBe(1120);
	});
});

describe('withholding subtrahend in its own currency, converted with the invoice rate', () => {
	const sub = (subtrahend: number | null, code: string | null = 'VES', symbol: string | null = 'Bs', base: 'subtotal' | 'taxes' = 'subtotal') => ({
		id: null, withholdingId: 1, name: 'Ret. ISLR', rate: 3, base, subtrahend, subtrahendCurrencyCode: code, subtrahendCurrencySymbol: symbol
	});

	it('same currency as the invoice subtracts as is', () => {
		const inv = { ...priced(['VES', 'Bs'], 1, 'VES', 1000), withholdings: [sub(10)] };
		expect(withholdingsTotal(inv)).toBe(20);
		expect(amountDue(inv)).toBe(980);
		const eur = { ...priced(['EUR', '€'], 0.9, 'USD', 1000), withholdings: [sub(10, 'eur', '€')] };
		expect(subtrahendConverted(eur.withholdings[0], eur)).toBe(10);
		expect(withholdingsTotal(eur)).toBe(20);
	});

	it('rate currency: USD 10 on a VES invoice at 40 -> 400 -> amount 2600', () => {
		const inv = { ...priced(['VES', 'Bs'], 40, 'USD', 100000), withholdings: [sub(10, 'USD', '$')] };
		expect(subtrahendConverted(inv.withholdings[0], inv)).toBe(400);
		expect(withholdingsTotal(inv)).toBe(2600);
		expect(withholdingsWithUnavailableCurrency(inv)).toEqual([]);
	});

	it('VES subtrahend on a USD invoice with VES rate currency converts (Bs 400 -> 10.00 -> 20.00)', () => {
		const inv = { ...priced(['USD', '$'], 0.025, 'VES', 1000), withholdings: [sub(400)] };
		expect(subtrahendConverted(inv.withholdings[0], inv)).toBe(10);
		expect(withholdingsTotal(inv)).toBe(20);
	});

	it('changing the rate recalculates from the snapshot', () => {
		const inv = { ...priced(['USD', '$'], 0.02, 'VES', 1000), withholdings: [sub(400)] };
		expect(withholdingsTotal(inv)).toBe(22);
	});

	it('a currency that is neither the invoice nor the rate one is not convertible and blocks saving', () => {
		const inv = { ...priced(['USD', '$'], 0.9, 'VES', 1000), withholdings: [sub(5, 'EUR', '€'), sub(null)] };
		expect(subtrahendConverted(inv.withholdings[0], inv)).toBeNull();
		expect(withholdingsTotal(inv)).toBe(60);
		expect(withholdingsWithUnavailableCurrency(inv)).toEqual([inv.withholdings[0]]);
		expect(withholdingsWithUnavailableCurrency({ ...inv, currencyCode: 'eur' })).toEqual([]);
		expect(withholdingsWithUnavailableCurrency({ ...inv, withholdings: [sub(5, null, null)] })).toHaveLength(1);
	});

	it('a subtrahend larger than the amount leaves 0', () => {
		const inv = { ...priced(['VES', 'Bs'], 1, 'VES', 1000), withholdings: [sub(500)] };
		expect(withholdingsTotal(inv)).toBe(0);
		expect(amountDue(inv)).toBe(1000);
	});

	it('without subtrahend (null, undefined or 0) nothing changes', () => {
		const inv = { ...priced(['VES', 'Bs'], 1, 'VES', 1000), withholdings: [sub(null, null, null), sub(0), { ...sub(null), subtrahend: undefined }] };
		expect(withholdingsTotal(inv)).toBe(90);
		expect(withholdingsWithUnavailableCurrency(inv)).toEqual([]);
	});
});

describe('isUnsent', () => {
	const base = { ...newInvoice('issued'), id: 1, status: 'PENDIENTE' as const };
	it('is true for an issued, pending invoice that was never emailed', () => {
		expect(isUnsent(base)).toBe(true);
	});
	it('is false for received, paid, voided or emailed invoices', () => {
		expect(isUnsent({ ...base, direction: 'received' })).toBe(false);
		expect(isUnsent({ ...base, status: 'PAGADA' })).toBe(false);
		expect(isUnsent({ ...base, status: 'ANULADA' })).toBe(false);
		expect(isUnsent({ ...base, email: { ...base.email, sentAt: '2026-01-01T00:00:00Z' } })).toBe(false);
	});
	it('is false for an invoice with an unconfirmed earlier attempt, which has its own state', () => {
		const unconfirmed = { ...base, email: { ...base.email, unconfirmed: true } };
		expect(isUnsent(unconfirmed)).toBe(false);
		expect(isEmailUnconfirmed(unconfirmed)).toBe(true);
		expect(isEmailUnconfirmed(base)).toBe(false);
		expect(isEmailUnconfirmed({ ...unconfirmed, status: 'PAGADA' })).toBe(true);
		expect(isEmailUnconfirmed({ ...unconfirmed, status: 'ANULADA' })).toBe(false);
		expect(isEmailUnconfirmed({ ...unconfirmed, email: { ...unconfirmed.email, sentAt: '2026-01-01T00:00:00Z' } })).toBe(false);
	});
	it('is false for an unsaved invoice', () => {
		expect(isUnsent({ ...base, id: null })).toBe(false);
	});
});

describe('USDT notes', () => {
	it('converts a VES note referenced to USDT', () => {
		expect(totalInRateCurrency(priced(['VES', 'Bs'], 1084.5, 'USDT', 10845))).toBe(10);
	});

	it('converts a USDT note referenced to VES', () => {
		expect(totalInRateCurrency(priced(['USDT', 'USDT'], 1 / 1084.5, 'VES', 10))).toBe(10845);
	});
});
