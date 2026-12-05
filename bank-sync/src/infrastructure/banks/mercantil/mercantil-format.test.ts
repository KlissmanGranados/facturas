import assert from 'node:assert/strict';
import { test } from 'node:test';

import {
	accountOptionIndex,
	isBankRequest,
	isSyntheticSummaryRow,
	parseMercantilDate,
	resolveMonthOptions,
	selectMonthsForPeriod,
	toTsv
} from './mercantil-format.ts';
import { MercantilOnlineParser } from './mercantil-parser.ts';

test('picks the single account whose visible trailing digits end with the suffix', () => {
	const accounts = ['Cuenta Corriente •••• 3245', 'Cuenta Ahorro ••••1234'];
	assert.equal(accountOptionIndex(accounts, '3245'), 0);
	assert.equal(accountOptionIndex(accounts, '245'), 0);
	assert.equal(accountOptionIndex(accounts, '1234'), 1);
	assert.equal(accountOptionIndex(accounts, '9999'), undefined);
	assert.equal(accountOptionIndex(['Cuenta Corriente •••• 3245', 'Otra ••••3245'], '3245'), undefined);
});

test('matches a suffix longer than the visible digits when it ends with them', () => {
	assert.equal(accountOptionIndex(['Cuenta Corriente •••• 3245', 'Ahorro ••••1234'], '123245'), 0);
});

test('does not match a long suffix against a label with fewer than 4 visible digits', () => {
	assert.equal(accountOptionIndex(['Cuenta 45'], '12345'), undefined);
});

test('keeps positions of empty entries when matching', () => {
	assert.equal(accountOptionIndex(['', 'Corriente ••••3245', 'Ahorro ••••1234'], '1234'), 2);
});

test('returns undefined for an ambiguous long suffix', () => {
	assert.equal(accountOptionIndex(['A •••• 3245', 'B ••••3245'], '123245'), undefined);
});

test('pins boundary cases of long and short suffix matching', () => {
	assert.equal(accountOptionIndex(['X ••• 245'], '123245'), undefined);
	assert.equal(accountOptionIndex(['X ••••3245'], '45'), 0);
	assert.equal(accountOptionIndex(['A ••••32456'], '123245'), undefined);
});

test('parses dd/mm/yyyy dates and rejects impossible calendar dates', () => {
	assert.equal(parseMercantilDate('04/12/2026'), '2026-12-04');
	assert.equal(parseMercantilDate('31/02/2026'), undefined);
	assert.equal(parseMercantilDate('2026-12-04'), undefined);
});

test('identifies synthetic Saldo Inicial and Saldo Final rows', () => {
	assert.equal(isSyntheticSummaryRow('000000000000000', 'Saldo Final'), true);
	assert.equal(isSyntheticSummaryRow('000000000000000', 'SALDO INICIAL'), true);
	assert.equal(isSyntheticSummaryRow('000084439383224', 'Saldo Final'), false);
	assert.equal(isSyntheticSummaryRow('000000000000000', 'Transferencia'), false);
});

test('resolves rolling 12-month dropdown options across a year boundary', () => {
	const options = ['Febrero', 'Enero', 'Diciembre', 'Noviembre', 'Marzo'];
	const resolved = resolveMonthOptions(options, 2027);
	assert.deepEqual(
		resolved.map((o) => `${o.year}-${String(o.month).padStart(2, '0')}`),
		['2027-02', '2027-01', '2026-12', '2026-11', '2026-03']
	);
	assert.deepEqual(selectMonthsForPeriod(options, 2027, '2026-12-15', '2027-01-10'), [1, 2]);
});

test('uses explicit years in month options when present', () => {
	const options = ['Diciembre 2026', 'Noviembre 2026', 'Junio 2026'];
	assert.deepEqual(selectMonthsForPeriod(options, 2026, '2026-06-01', '2026-11-30'), [1, 2]);
	assert.deepEqual(selectMonthsForPeriod(options, 2026, '2025-01-01', '2025-12-31'), []);
});

test('allows only Mercantil hosts and local browser schemes', () => {
	assert.equal(isBankRequest('https://www30.mercantilbanco.com/login'), true);
	assert.equal(isBankRequest('https://apimbu.mercantilbanco.com/mercantil-banco/internal-prod/v2/accounts/movements'), true);
	assert.equal(isBankRequest('blob:https://www30.mercantilbanco.com/123'), true);
	assert.equal(isBankRequest('https://www.google-analytics.com/g/collect'), false);
	assert.equal(isBankRequest('https://eum-coral-saas.instana.io/'), false);
	assert.equal(isBankRequest('https://mercantilbanco.com.evil.example/x.js'), false);
});

test('serializes rows as TSV that the parser reads back', () => {
	const text = toTsv([
		{
			date: '15/06/2026',
			reference: ' 000084739383224 ',
			description: 'PAGO\tMOVIL\n  INTERBANCARIO',
			indicator: 'DEBITO',
			amount: '470,00'
		}
	]);
	assert.equal(
		text,
		'Fecha\tReferencia\tDescripción\tTipo\tMonto\n' +
			'15/06/2026\t000084739383224\tPAGO MOVIL INTERBANCARIO\tDEBITO\t470,00\n'
	);
	const [movement] = new MercantilOnlineParser().parse(text);
	assert.equal(movement.bookedOn, '2026-06-15');
	assert.equal(movement.amountCents, -47000);
	assert.equal(movement.balanceCents, null);
});
