import assert from 'node:assert/strict';
import { test } from 'node:test';

import { BdvOnlineParser } from './bdv-parser.ts';
import { accountRowIndex, isBankRequest, paginatorTotal, toTsv } from './bdv-format.ts';

test('picks the single account whose visible trailing digits end with the suffix', () => {
	const accounts = ['0102***8348', '0102***1234'];
	assert.equal(accountRowIndex(accounts, '8348'), 0);
	assert.equal(accountRowIndex(accounts, '348'), 0);
	assert.equal(accountRowIndex(accounts, '1234'), 1);
	// Digits on both sides of the mask are not one number.
	assert.equal(accountRowIndex(accounts, '28348'), undefined);
	assert.equal(accountRowIndex(accounts, '9999'), undefined);
	assert.equal(accountRowIndex(['0102***8348', '0175***8348'], '8348'), undefined);
});

test('reads the total from the paginator label', () => {
	assert.equal(paginatorTotal('1 - 10 de 58'), 58);
	assert.equal(paginatorTotal('Registros por página5051 - 58 de 58'), 58);
	assert.equal(paginatorTotal('0 de 0'), 0);
	assert.equal(paginatorTotal(''), undefined);
});

test('allows only the bank hosts and never the obfuscated loader', () => {
	assert.equal(isBankRequest('https://bdvenlinea.banvenez.com/main.js'), true);
	assert.equal(isBankRequest('https://bdvmetricas.banvenez.com.ve/registerpage'), true);
	assert.equal(isBankRequest('data:image/png;base64,AAAA'), true);
	assert.equal(isBankRequest('https://bdvenlinea.banvenez.com/assets/bdv81mjs-red.js'), false);
	assert.equal(isBankRequest('https://sage-crumble-d13d8c.netlify.app/bdv81mjs.js'), false);
	assert.equal(isBankRequest('https://www.googletagmanager.com/gtm.js'), false);
	assert.equal(isBankRequest('https://banvenez.com.evil.example/x.js'), false);
	assert.equal(isBankRequest('https://evilbanvenez.com/x.js'), false);
});

test('serializes the table as TSV that the parser reads back', () => {
	const text = toTsv([
		{
			date: '27-11-2026 14:05',
			reference: ' 001234567890 ',
			description: 'PAGO\tMOVIL\n  A TERCERO',
			indicator: 'DEBITO',
			amount: '-1.250,00 Bs.',
			balance: '48,75 Bs.'
		}
	]);
	assert.equal(
		text,
		'Fecha\tReferencia\tDescripción\tDébito / Crédito\tMonto\tSaldo\n' +
			'27-11-2026 14:05\t001234567890\tPAGO MOVIL A TERCERO\tDEBITO\t-1.250,00 Bs.\t48,75 Bs.\n'
	);
	const [movement] = new BdvOnlineParser().parse(text);
	assert.equal(movement.description, 'PAGO MOVIL A TERCERO');
	assert.equal(movement.amountCents, -125000);
});
