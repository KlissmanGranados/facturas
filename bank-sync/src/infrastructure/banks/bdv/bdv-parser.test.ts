import assert from 'node:assert/strict';
import { test } from 'node:test';

import { SyncError } from '../../../domain/errors.ts';
import { BdvOnlineParser } from './bdv-parser.ts';

const parser = new BdvOnlineParser();
const HEADER = 'Fecha\tReferencia\tDescripción\tDébito / Crédito\tMonto\tSaldo';

// Synthetic rows, newest first as the bank's table lists them.
const NEWEST_FIRST = [
	HEADER,
	'27-11-2026 14:05\t001234567890\tPAGO MOVIL A TERCERO\tDEBITO\t-1.250,00 Bs.\t48,75 Bs.',
	'26-11-2026 09:30\t0098765432101\tTRANSFERENCIA RECIBIDA\tCREDITO\t1.200,00 Bs.\t1.298,75 Bs.',
	'25-11-2026 18:00\t001234567891\tCOMISION\tDEBITO\t-1,25 Bs.\t98,75 Bs.'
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

test('the parser declares the BDV_ONLINE format code', () => {
	assert.equal(parser.format, 'BDV_ONLINE');
});

test('reads every row, oldest first, with amounts and balances in cents', () => {
	const movements = parser.parse(NEWEST_FIRST);
	assert.deepEqual(movements, [
		{
			bookedOn: '2026-11-25',
			reference: '001234567891',
			description: 'COMISION',
			amountCents: -125,
			balanceCents: 9875,
			rawLine: '25-11-2026 18:00\t001234567891\tCOMISION\tDEBITO\t-1,25 Bs.\t98,75 Bs.'
		},
		{
			bookedOn: '2026-11-26',
			reference: '0098765432101',
			description: 'TRANSFERENCIA RECIBIDA',
			amountCents: 120000,
			balanceCents: 129875,
			rawLine: '26-11-2026 09:30\t0098765432101\tTRANSFERENCIA RECIBIDA\tCREDITO\t1.200,00 Bs.\t1.298,75 Bs.'
		},
		{
			bookedOn: '2026-11-27',
			reference: '001234567890',
			description: 'PAGO MOVIL A TERCERO',
			amountCents: -125000,
			balanceCents: 4875,
			rawLine: '27-11-2026 14:05\t001234567890\tPAGO MOVIL A TERCERO\tDEBITO\t-1.250,00 Bs.\t48,75 Bs.'
		}
	]);
});

test('keeps the order when the rows already go oldest first', () => {
	const lines = NEWEST_FIRST.split('\n');
	const oldestFirst = [lines[0], ...lines.slice(1).reverse()].join('\n');
	assert.deepEqual(
		parser.parse(oldestFirst).map((movement) => movement.bookedOn),
		['2026-11-25', '2026-11-26', '2026-11-27']
	);
});

test('orders same-day rows by their time', () => {
	const text = [
		HEADER,
		'27-11-2026 14:05\t2\tB\tCREDITO\t1,00 Bs.\t2,00 Bs.',
		'27-11-2026 08:00\t1\tA\tCREDITO\t1,00 Bs.\t1,00 Bs.'
	].join('\n');
	assert.deepEqual(
		parser.parse(text).map((movement) => movement.reference),
		['1', '2']
	);
});

test('a header-only or empty text yields no movements', () => {
	assert.deepEqual(parser.parse(`${HEADER}\n`), []);
	assert.deepEqual(parser.parse(''), []);
});

test('tolerates CRLF line endings and amounts without the currency', () => {
	const text = `${HEADER}\r\n01-12-2026\t77\tX\tCREDITO\t10,00\t10,00\r\n`;
	const [movement] = parser.parse(text);
	assert.equal(movement.bookedOn, '2026-12-01');
	assert.equal(movement.amountCents, 1000);
	assert.equal(movement.rawLine, '01-12-2026\t77\tX\tCREDITO\t10,00\t10,00');
});

test('accepts a movement without a reference (an interest credit)', () => {
	const [movement] = parser.parse(`${HEADER}\n27-11-2026 10:00\t\tABONO DE INTERESES\tCREDITO\t12,34 Bs.\t1.012,34 Bs.`);
	assert.equal(movement.reference, '');
	assert.equal(movement.description, 'ABONO DE INTERESES');
	assert.equal(movement.amountCents, 1234);
});

test('fails on a row whose sign contradicts DEBITO or CREDITO, naming the line', () => {
	const debit = parseError(`${HEADER}\n27-11-2026 10:00\t1\tX\tDEBITO\t5,00 Bs.\t5,00 Bs.`);
	assert.equal(debit.code, 'PARSE_FAILED');
	assert.equal(debit.detail, 'line 2');
	const credit = parseError(`${HEADER}\n27-11-2026 10:00\t1\tX\tCREDITO\t-5,00 Bs.\t5,00 Bs.`);
	assert.equal(credit.detail, 'line 2');
});

test('fails on unreadable rows, naming the line', () => {
	const cases = [
		'27/11/2026 10:00\t1\tX\tDEBITO\t-5,00 Bs.\t5,00 Bs.',
		'31-02-2026 10:00\t1\tX\tDEBITO\t-5,00 Bs.\t5,00 Bs.',
		'27-11-2026 10:00\t1\tX\tOTRO\t-5,00 Bs.\t5,00 Bs.',
		'27-11-2026 10:00\t1\tX\tDEBITO\t-5 Bs.\t5,00 Bs.',
		'27-11-2026 10:00\t1\tX\tDEBITO\t-5,00 Bs.',
		'27-11-2026 10:00\t1\tX\tDEBITO\t-5,00 Bs.\tabc'
	];
	for (const row of cases) {
		const error = parseError(`${HEADER}\n\n${row}`);
		assert.equal(error.code, 'PARSE_FAILED', row);
		assert.equal(error.detail, 'line 3', row);
	}
});
