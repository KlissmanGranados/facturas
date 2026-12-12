import { describe, expect, it } from 'vitest';
import { amountDue, amountDueInRateCurrency, itemSubtotal, newInvoice, subtotal, taxesTotal, total, totalInRateCurrency, withholdingsTotal, type Invoice } from './invoice';
import { roundMoney, roundMoneyNear, roundV1, roundV2, roundV2Near, type AmountsVersion } from './money';
import { taxAmount, taxAmountsByKey } from './tax';
import { subtrahendConverted, withholdingAmount, type InvoiceWithholding } from './withholding';
import { num, readVectors, roundInput, type Cell, type InvoiceFigures, type InvoiceVector } from './rounding-vectors.support';

/**
 * The contract with the backend: `backend/tests/fixtures/rounding-vectors.json`, read from its backend path. Every entry is
 * asserted bit for bit (`Object.is`, so `-0` and `NaN` count) for both versions. The file's numbers are the shortest decimal
 * of their double, which `JSON.parse` reads back exactly, so nothing in it needs other handling; only the not-finite values
 * are strings (`num`).
 */
const vectors = readVectors();
const VERSIONS: AmountsVersion[] = [1, 2];

describe('the vectors file', () => {
	it('is read from the backend and holds the rounding and invoice entries', () => {
		expect(vectors.round.length).toBeGreaterThan(6000);
		expect(vectors.invoices.length).toBeGreaterThanOrEqual(700);
	});
});

describe('rounding vectors', () => {
	for (const version of VERSIONS) {
		it(`version ${version} gives the backend's double for every one of the ${vectors.round.length} entries`, () => {
			const wrong = vectors.round.filter((entry) => {
				const { value, magnitude } = roundInput(entry);
				const expected = num(version === 1 ? entry.v1 : entry.v2);
				const direct = version === 1 ? roundV1(value) : roundV2Near(value, magnitude);
				return !Object.is(direct, expected) || !Object.is(roundMoneyNear(version, value, magnitude), expected) || (entry.kind !== 'net' && !Object.is(roundMoney(version, value), expected));
			});
			expect(wrong.slice(0, 5)).toEqual([]);
			expect(wrong.length).toBe(0);
		});
	}
});

const figuresOf = (figures: InvoiceFigures) => ({
	itemSubtotals: figures.item_subtotals.map(num),
	taxAmounts: figures.tax_amounts.map(num),
	withholdingAmounts: figures.withholding_amounts.map(num),
	subtrahendsConverted: figures.subtrahends_converted.map((cell) => (cell === null ? null : num(cell))),
	subtotal: num(figures.subtotal),
	taxesTotal: num(figures.taxes_total),
	total: num(figures.total),
	totalInRateCurrency: num(figures.total_in_rate_currency),
	withholdingsTotal: num(figures.withholdings_total),
	amountDue: num(figures.amount_due),
	amountDueInRateCurrency: num(figures.amount_due_in_rate_currency)
});

function noteOf(entry: InvoiceVector, version: AmountsVersion): Invoice {
	return {
		...newInvoice('issued'),
		amountsVersion: version,
		currencyCode: entry.currency_code,
		rateCurrencyCode: entry.rate_currency_code,
		exchangeRate: num(entry.exchange_rate),
		items: entry.items.map((item) => ({ id: null, invoiceId: null, description: 'x', quantity: num(item.quantity), unitPrice: num(item.unit_price) })),
		taxes: entry.taxes.map((tax) => ({ id: null, taxId: null, key: tax.key, name: 'T', rate: num(tax.rate) })),
		withholdings: entry.withholdings.map(
			(w): InvoiceWithholding => ({
				id: null,
				withholdingId: null,
				name: 'W',
				rate: num(w.rate),
				base: w.base as InvoiceWithholding['base'],
				baseTaxKey: w.base_tax_key,
				subtrahend: w.subtrahend == null ? null : num(w.subtrahend),
				subtrahendCurrencyCode: w.subtrahend == null ? null : (w.subtrahend_currency_code ?? 'USD'),
				subtrahendKind: w.subtrahend == null ? 'none' : 'fixed'
			})
		)
	};
}

/** Every figure of a note, through the web's public functions, in the shape of the vectors. */
function computed(invoice: Invoice) {
	const version = invoice.amountsVersion;
	const base = subtotal(invoice);
	const taxes = taxesTotal(invoice);
	const lines = taxAmountsByKey(invoice.taxes, base, version);
	return {
		itemSubtotals: invoice.items.map((item) => itemSubtotal(item, version)),
		taxAmounts: invoice.taxes.map((tax) => taxAmount(tax, base, version)),
		withholdingAmounts: invoice.withholdings.map((item) => withholdingAmount(item, base, taxes, invoice, lines)),
		subtrahendsConverted: invoice.withholdings.map((item) => subtrahendConverted(item, invoice)),
		subtotal: base,
		taxesTotal: taxes,
		total: total(invoice),
		totalInRateCurrency: totalInRateCurrency(invoice),
		withholdingsTotal: withholdingsTotal(invoice),
		amountDue: amountDue(invoice),
		amountDueInRateCurrency: amountDueInRateCurrency(invoice)
	};
}

const sameBits = (a: unknown, b: unknown): boolean => (typeof a === 'number' && typeof b === 'number' ? Object.is(a, b) : Array.isArray(a) && Array.isArray(b) ? a.length === b.length && a.every((x, i) => sameBits(x, b[i])) : a === b);

describe('invoice vectors', () => {
	for (const version of VERSIONS) {
		it(`version ${version} gives every figure of the ${vectors.invoices.length} notes the backend gives, bit for bit`, () => {
			const wrong: { index: number; field: string; got: unknown; expected: unknown }[] = [];
			vectors.invoices.forEach((entry, index) => {
				const got = computed(noteOf(entry, version));
				const expected = figuresOf(version === 1 ? entry.v1 : entry.v2);
				for (const field of Object.keys(expected) as (keyof typeof expected)[]) {
					if (!sameBits(got[field], expected[field])) wrong.push({ index, field, got: got[field], expected: expected[field] });
				}
			});
			expect(wrong.slice(0, 5)).toEqual([]);
			expect(wrong.length).toBe(0);
		});
	}

	it('has notes where the two versions differ, so the test can tell them apart', () => {
		const differing = vectors.invoices.filter((entry) => JSON.stringify(entry.v1) !== JSON.stringify(entry.v2));
		expect(differing.length).toBeGreaterThan(100);
	});
});

describe('version 2 with a magnitude', () => {
	it('is the plain rounding when the magnitude is the value itself', () => {
		for (const value of [0.145, 2.9 * 5 / 100, -0.145, 1e12, NaN, -0]) expect(Object.is(roundV2Near(value, value), roundV2(value))).toBe(true);
	});

	it('rounds a withholding with a subtrahend with the larger operand as its magnitude: 16583,00 at 7,5 % less 1212,17 is 31,55 at version 1 and 31,56 at version 2', () => {
		const withholding: InvoiceWithholding = { id: null, withholdingId: null, name: 'W', rate: 7.5, base: 'subtotal', subtrahend: 1212.17, subtrahendCurrencyCode: 'USD', subtrahendKind: 'fixed' };
		const context = (amountsVersion: AmountsVersion) => ({ amountsVersion, currencyCode: 'USD', rateCurrencyCode: 'USD', exchangeRate: 1 });
		expect(withholdingAmount(withholding, 16583, 0, context(1))).toBe(31.55);
		expect(withholdingAmount(withholding, 16583, 0, context(2))).toBe(31.56);
	});

	it('refuses to guess a rounding vector kind it does not know', () => {
		expect(() => roundInput({ kind: 'cube' as never, a: 1, b: 1 })).toThrow(/unknown rounding vector kind "cube"/);
	});
});

describe('the cells JSON cannot write as numbers', () => {
	it('reads the strings as the not-finite doubles', () => {
		const cells: Cell[] = ['NaN', 'Infinity', '-Infinity'];
		expect(cells.map(num)).toEqual([NaN, Infinity, -Infinity]);
	});
});
