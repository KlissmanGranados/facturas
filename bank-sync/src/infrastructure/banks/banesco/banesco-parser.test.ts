// Parity with the backend's BanescoTxtParser and parse_ves_amount: the cases
// mirror backend/tests/statements/main.rs and backend/src/domain/statement.rs.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

import { SyncError } from '../../../domain/errors.ts';
import { decodeStatementBytes } from './banesco-format.ts';
import { BanescoTxtParser, parseVesAmount } from './banesco-parser.ts';

const FIXTURE = readFileSync(new URL('./fixtures/banesco_synthetic.txt', import.meta.url));
const parser = new BanescoTxtParser();
const text = (): string => decodeStatementBytes(FIXTURE);

function parseError(input: string): SyncError {
	try {
		parser.parse(input);
	} catch (error) {
		assert.ok(error instanceof SyncError);
		return error;
	}
	throw new assert.AssertionError({ message: 'expected parse to fail' });
}

test('the parser declares the backend format code', () => {
	assert.equal(parser.format, 'BANESCO_TXT');
});

test('reads every row of a BOM + CRLF file', () => {
	assert.deepEqual([...FIXTURE.subarray(0, 3)], [0xef, 0xbb, 0xbf]);
	const rows = parser.parse(text());
	assert.equal(rows.length, 5);
	const first = rows[0];
	assert.equal(first.bookedOn, '2026-09-02');
	assert.equal(first.reference, '100000000001');
	assert.equal(first.description, 'COMPRA POS CTACTE');
	assert.equal(first.amountCents, -1_020_000);
	assert.equal(first.balanceCents, 26_411_808);
	assert.ok(!first.rawLine.endsWith('\r'));
	assert.ok(first.rawLine.startsWith('02/09/2026 100000000001 COMPRA POS CTACTE'));
	assert.equal(rows[1].amountCents, 10_118_100);
	assert.equal(rows[1].description, 'TRFMB 0134 V000000001 JOHN DOE 4508');
	assert.equal(rows[4].bookedOn, '2026-09-07');
	assert.equal(rows[4].balanceCents, 524_908);
});

test('keeps rows that share a reference and negative balances', () => {
	const rows = parser.parse(text());
	assert.equal(rows[1].reference, rows[2].reference);
	assert.equal(rows[3].balanceCents, -1_475_092);
});

test('falls back to Latin-1 when the bytes are not UTF-8', () => {
	const latin1 = Buffer.from([...text()].map((char) => char.charCodeAt(0)));
	assert.throws(() => new TextDecoder('utf-8', { fatal: true }).decode(latin1));
	const decoded = decodeStatementBytes(latin1);
	assert.ok(decoded.includes('Descripción'));
	assert.equal(parser.parse(decoded).length, 5);
});

test('rejects a line it cannot read and names its number', () => {
	const error = parseError(`${text()}this is not a movement\r\n`);
	assert.equal(error.code, 'PARSE_FAILED');
	assert.match(error.detail ?? '', /\b7\b/);
	// An unsigned amount is not accepted either.
	assert.equal(parseError(text().replace('+20.000,00', ' 20.000,00')).code, 'PARSE_FAILED');
});

test('the parse failure detail never carries statement text', () => {
	const error = parseError(`Fecha Referencia Monto Saldo\nsecret-looking-text\n`);
	assert.ok(!(error.detail ?? '').includes('secret-looking-text'));
	assert.ok(!error.message.includes('secret-looking-text'));
});

test('skips headers and blank lines; an empty file has no movements', () => {
	assert.deepEqual(parser.parse(''), []);
	assert.deepEqual(parser.parse('\n  \n\t\n'), []);
	assert.deepEqual(parser.parse('  Fecha Referencia Descripcion Monto Saldo\n'), []);
	// A header-like line missing one of the words is a row candidate, so it fails.
	assert.equal(parseError('Fecha Referencia Monto\n').code, 'PARSE_FAILED');
});

test('row rules: tokens, date, reference, signed amount, balance', () => {
	const ok = '01/10/2026 123 A 1.000,00 5,00'; // amount without sign
	assert.equal(parseError(ok).code, 'PARSE_FAILED');
	assert.equal(parser.parse('01/10/2026 123 A +1.000,00 5,00')[0].amountCents, 100_000);
	// Fewer than five tokens.
	assert.equal(parseError('01/10/2026 123 +1,00 5,00').code, 'PARSE_FAILED');
	// Non-numeric reference, bad date, bad balance.
	assert.equal(parseError('01/10/2026 12a A +1,00 5,00').code, 'PARSE_FAILED');
	assert.equal(parseError('31/02/2026 123 A +1,00 5,00').code, 'PARSE_FAILED');
	assert.equal(parseError('2026-10-01 123 A +1,00 5,00').code, 'PARSE_FAILED');
	assert.equal(parseError('01/10/2026 123 A +1,00 5,0').code, 'PARSE_FAILED');
	// Description keeps words joined by single spaces; raw line is trimmed at the end only.
	const row = parser.parse('  01/10/2026 123   MANY   WORDS  +1,00 -5,00  \r\n')[0];
	assert.equal(row.description, 'MANY WORDS');
	assert.equal(row.balanceCents, -500);
	assert.equal(row.rawLine, '  01/10/2026 123   MANY   WORDS  +1,00 -5,00');
});

test('overlapping files share their rows', () => {
	const lines = text().split(/\r?\n/);
	const partial = [lines[0], ...lines.slice(3)].join('\r\n');
	const full = parser.parse(text());
	assert.deepEqual(parser.parse(partial), full.slice(2));
});

test('parseVesAmount reads every form the banks print', () => {
	const cases: [string, number][] = [
		['-1.234,56', -123_456],
		['+101.181,00', 10_118_100],
		['264.118,08', 26_411_808],
		['0,00', 0],
		['-0,00', 0],
		['0.00', 0],
		['12.50', 1250],
		['1234,50', 123_450],
		[' -54,00 ', -5400],
		['1.234.567,89', 123_456_789]
	];
	for (const [raw, cents] of cases) {
		assert.equal(parseVesAmount(raw), cents, raw);
		assert.ok(!Object.is(parseVesAmount(raw), -0), `${raw} is not negative zero`);
	}
});

test('parseVesAmount rejects garbage and ambiguity', () => {
	for (const bad of [
		'', '-', '+', 'abc', '1.234', '1,2', '1,234', '12,345,67', '1..234,56', '1.23,45',
		'1234.567,89', '--1,00', '1 000,00', '99999999999999999999,00', ',50', '1,5a'
	]) {
		assert.equal(parseVesAmount(bad), undefined, JSON.stringify(bad));
	}
});
