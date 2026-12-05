import assert from 'node:assert/strict';
import { test } from 'node:test';

import { SyncError } from '../../../domain/errors.ts';
import { MercantilOnlineParser } from './mercantil-parser.ts';

const parser = new MercantilOnlineParser();
const HEADER = 'Fecha\tReferencia\tDescripción\tTipo\tMonto';

const NEWEST_FIRST = [
	HEADER,
	'15/06/2026\t000084739383224\tPAGO MOVIL INTERBANCARIO\tDEBITO\t470,00',
	'04/06/2026\t000047900077235\tTRANSF ENTRE CTAS BM PERS JURIDICA\tCREDITO\t7.780,00',
	'01/06/2026\t000025515746036\tPAGO A TERCEROS VIA INTERNET\tDEBITO\t1.000,00'
].join('\n');

function parseError(input: string): SyncError {
	try {
		parser.parse(input);
	} catch (error) {
		assert.ok(error instanceof SyncError);
		return error;
	}
	throw new assert.AssertionError({ message: 'expected parse to fail' });
}

test('the parser declares the MERCANTIL_ONLINE format code', () => {
	assert.equal(parser.format, 'MERCANTIL_ONLINE');
});

test('reads every row oldest first with signed amounts and null balance', () => {
	const movements = parser.parse(NEWEST_FIRST);
	assert.deepEqual(movements, [
		{
			bookedOn: '2026-06-01',
			reference: '000025515746036',
			description: 'PAGO A TERCEROS VIA INTERNET',
			amountCents: -100000,
			balanceCents: null,
			rawLine: '01/06/2026\t000025515746036\tPAGO A TERCEROS VIA INTERNET\tDEBITO\t1.000,00'
		},
		{
			bookedOn: '2026-06-04',
			reference: '000047900077235',
			description: 'TRANSF ENTRE CTAS BM PERS JURIDICA',
			amountCents: 778000,
			balanceCents: null,
			rawLine: '04/06/2026\t000047900077235\tTRANSF ENTRE CTAS BM PERS JURIDICA\tCREDITO\t7.780,00'
		},
		{
			bookedOn: '2026-06-15',
			reference: '000084739383224',
			description: 'PAGO MOVIL INTERBANCARIO',
			amountCents: -47000,
			balanceCents: null,
			rawLine: '15/06/2026\t000084739383224\tPAGO MOVIL INTERBANCARIO\tDEBITO\t470,00'
		}
	]);
});

test('keeps the order when rows already go oldest first', () => {
	const lines = NEWEST_FIRST.split('\n');
	const oldestFirst = [lines[0], ...lines.slice(1).reverse()].join('\n');
	assert.deepEqual(
		parser.parse(oldestFirst).map((m) => m.bookedOn),
		['2026-06-01', '2026-06-04', '2026-06-15']
	);
});

test('handles empty files and header-only TSV', () => {
	assert.deepEqual(parser.parse(`${HEADER}\n`), []);
	assert.deepEqual(parser.parse(''), []);
});

test('tolerates CRLF, currency suffix and negative debit amounts', () => {
	const text = `${HEADER}\r\n30/06/2026\t000071600000000\tEMISION EDO DE CTA\tDEBITO\t-1,87 Bs.\r\n`;
	const [movement] = parser.parse(text);
	assert.equal(movement.bookedOn, '2026-06-30');
	assert.equal(movement.amountCents, -187);
	assert.equal(movement.rawLine, '30/06/2026\t000071600000000\tEMISION EDO DE CTA\tDEBITO\t-1,87 Bs.');
});

test('rejects a negative amount marked CREDITO, naming the line', () => {
	const err = parseError(`${HEADER}\n01/06/2026\t123\tX\tCREDITO\t-5,00`);
	assert.equal(err.code, 'PARSE_FAILED');
	assert.equal(err.detail, 'line 2');
});

test('fails on unreadable rows, naming the line', () => {
	const cases = [
		'01-06-2026\t1\tX\tDEBITO\t5,00',
		'31/02/2026\t1\tX\tDEBITO\t5,00',
		'01/06/2026\t1\t\tDEBITO\t5,00',
		'01/06/2026\t1\tX\tOTRO\t5,00',
		'01/06/2026\t1\tX\tDEBITO\t5',
		'01/06/2026\t1\tX\tDEBITO'
	];
	for (const row of cases) {
		const error = parseError(`${HEADER}\n\n${row}`);
		assert.equal(error.code, 'PARSE_FAILED', row);
		assert.equal(error.detail, 'line 3', row);
	}
});
