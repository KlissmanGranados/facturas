import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

/**
 * The rounding vectors shared with the backend (`backend/tests/fixtures/rounding-vectors.json`): the contract between the
 * two implementations. They are read from their backend path at test time, never copied here, so an amended file is
 * picked up with no change. A JSON number is the shortest decimal of its double, which `JSON.parse` reads back exactly;
 * a value JSON has no number for is a string (`"NaN"`, `"Infinity"`, `"-Infinity"`) and `-0.0` is the number `-0`.
 */
const PATH = fileURLToPath(new URL('../../../../backend/tests/fixtures/rounding-vectors.json', import.meta.url));

export type VectorKind = 'percent' | 'product' | 'quotient' | 'raw' | 'net';
export type Cell = number | string;

export interface RoundVector {
	kind: VectorKind;
	a: Cell;
	b: Cell;
	/** `net` only: the amount deducted. */
	c?: Cell;
	v1: Cell;
	v2: Cell;
}

export interface InvoiceFigures {
	item_subtotals: Cell[];
	tax_amounts: Cell[];
	withholding_amounts: Cell[];
	subtrahends_converted: (Cell | null)[];
	subtotal: Cell;
	taxes_total: Cell;
	total: Cell;
	total_in_rate_currency: Cell;
	withholdings_total: Cell;
	amount_due: Cell;
	amount_due_in_rate_currency: Cell;
}

export interface InvoiceVector {
	currency_code: string;
	rate_currency_code: string;
	exchange_rate: Cell;
	items: { quantity: Cell; unit_price: Cell }[];
	taxes: { key: string; rate: Cell }[];
	withholdings: { base: string; base_tax_key: string | null; rate: Cell; subtrahend?: Cell | null; subtrahend_currency_code?: string | null }[];
	v1: InvoiceFigures;
	v2: InvoiceFigures;
}

export interface Vectors {
	round: RoundVector[];
	invoices: InvoiceVector[];
}

export function readVectors(): Vectors {
	if (!existsSync(PATH)) {
		throw new Error(`The rounding vectors file is missing: ${PATH}. It is the contract with the backend (backend/tests/fixtures/rounding-vectors.json); the web tests need the repository checked out whole.`);
	}
	return JSON.parse(readFileSync(PATH, 'utf8')) as Vectors;
}

/** A cell as a double: a string stands for a value JSON has no number for. */
export function num(cell: Cell): number {
	if (typeof cell === 'number') return cell;
	if (cell === 'NaN') return NaN;
	if (cell === 'Infinity') return Infinity;
	if (cell === '-Infinity') return -Infinity;
	throw new Error(`unknown vector cell ${JSON.stringify(cell)}`);
}

/**
 * The input of a `round` entry, as the one IEEE-754 operation sequence its kind names, in that order, and the magnitude
 * version 2 takes it with: the value itself, except for `net` (`a * b / 100 - c`, no clamp), whose magnitude is the larger
 * of `|a * b / 100|` and `|c|`, by an explicit comparison. A kind this reader does not know fails loudly: the file has
 * changed in a way the contract test does not cover.
 */
export function roundInput(entry: Pick<RoundVector, 'kind' | 'a' | 'b' | 'c'>): { value: number; magnitude: number } {
	const a = num(entry.a);
	const b = num(entry.b);
	const same = (value: number) => ({ value, magnitude: value });
	switch (entry.kind) {
		case 'percent':
			return same((a * b) / 100);
		case 'product':
			return same(a * b);
		case 'quotient':
			return same(a / b);
		case 'raw':
			return same(a);
		case 'net': {
			if (entry.c === undefined) throw new Error('a `net` rounding vector has no `c`');
			const gross = (a * b) / 100;
			const deduction = num(entry.c);
			return { value: gross - deduction, magnitude: Math.abs(deduction) > Math.abs(gross) ? Math.abs(deduction) : Math.abs(gross) };
		}
		default:
			throw new Error(`unknown rounding vector kind ${JSON.stringify((entry as { kind: unknown }).kind)}: the contract test does not know how to compute its input`);
	}
}
