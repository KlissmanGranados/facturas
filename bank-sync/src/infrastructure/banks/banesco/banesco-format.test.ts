import assert from 'node:assert/strict';
import { test } from 'node:test';

import { isLoginErrorPage, loginErrorPageFailure } from './banesco-format.ts';

const EXPIRED = ' BANESCONLINE\n\n Su Clave de Acceso está vencida.\tGUVU005 SWEB0069 ';

test('the login error page is recognized by its path, whatever its query string', () => {
	assert.equal(isLoginErrorPage('https://www.banesconline.com/mantis/Website/CAU/Comunes/Error.aspx'), true);
	assert.equal(isLoginErrorPage('https://www.banesconline.com/mantis/Website/CAU/Comunes/Error.aspx?x=1'), true);
	assert.equal(isLoginErrorPage('https://www.banesconline.com/mantis/Website/CAU/inicio/LoginDNA.aspx'), false);
	assert.equal(isLoginErrorPage('https://www.banesconline.com/mantis/Website/Login.aspx?next=/Comunes/Error.aspx'), false);
	assert.equal(isLoginErrorPage('about:blank'), false);
	assert.equal(isLoginErrorPage(''), false);
});

test('an error page after the password is a rejected login carrying the bank text, so it is never retried', () => {
	const failure = loginErrorPageFailure(EXPIRED, true);
	assert.equal(failure.code, 'LOGIN_REJECTED');
	assert.equal(failure.detail, 'Su Clave de Acceso está vencida. GUVU005 SWEB0069');
});

test('an error page before the password stays retryable and still carries the bank text', () => {
	const failure = loginErrorPageFailure('BANESCONLINE Servicio no disponible', false);
	assert.equal(failure.code, 'BANK_UNAVAILABLE');
	assert.equal(failure.detail, 'Servicio no disponible');
});

test('the detail masks long numbers, is bounded and is never empty', () => {
	assert.equal(loginErrorPageFailure('Cuenta 01340000001234 bloqueada', true).detail, 'Cuenta *** bloqueada');
	assert.equal(loginErrorPageFailure('a'.repeat(500), true).detail?.length, 200);
	assert.equal(loginErrorPageFailure(' BANESCONLINE ', true).detail, 'Error.aspx without a message');
});
