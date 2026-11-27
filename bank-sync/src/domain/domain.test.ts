import assert from 'node:assert/strict';
import { test } from 'node:test';

import { SyncError } from './errors.ts';
import { parseExportRequest, parseJobRequest } from './export-request.ts';
import { findAnswer } from './security-questions.ts';

const body = {
	username: 'user01',
	password: 'secret123',
	securityAnswers: [{ question: '¿Nombre de tu primera mascota?', answer: 'Firulais' }],
	accountSuffix: '4508',
	from: '2026-11-01',
	to: '2026-11-27'
};

test('parseExportRequest builds the request with the bank from the transport', () => {
	assert.deepEqual(parseExportRequest('banesco', body), {
		bank: 'banesco',
		credentials: { username: 'user01', password: 'secret123', securityAnswers: body.securityAnswers },
		accountSuffix: '4508',
		from: '2026-11-01',
		to: '2026-11-27'
	});
});

test('parseExportRequest treats missing securityAnswers as none', () => {
	const { securityAnswers: _omit, ...rest } = body;
	assert.deepEqual(parseExportRequest('banesco', rest).credentials.securityAnswers, []);
});

test('the last stored reference is optional and travels from the job', () => {
	assert.equal(parseExportRequest('bdv', { ...body, lastReference: ' 001234567890 ' }).lastReference, '001234567890');
	assert.equal('lastReference' in parseExportRequest('bdv', body), false);
	const job = {
		bank: 'bdv',
		credentials: { username: 'user01', password: 'secret123', securityAnswers: [] },
		accountSuffix: '8348',
		from: '2026-11-01',
		to: '2026-11-27',
		lastReference: '001234567890'
	};
	assert.equal(parseJobRequest(job).lastReference, '001234567890');
});

test('parseExportRequest rejects bad input with INVALID_INPUT naming the field', () => {
	const cases: [unknown, RegExp][] = [
		[[], /"body"/],
		[null, /"body"/],
		[{ ...body, password: '' }, /"password"/],
		[{ ...body, username: 7 }, /"username"/],
		[{ ...body, accountSuffix: '45' }, /"accountSuffix"/],
		[{ ...body, from: '27/11/2026' }, /"from"/],
		[{ ...body, to: '2026-02-31' }, /"to"/],
		[{ ...body, from: '2026-11-28' }, /must not be after/],
		[{ ...body, securityAnswers: 'x' }, /"securityAnswers"/],
		[{ ...body, securityAnswers: [{ question: 'x' }] }, /"securityAnswers\[0\]\.answer"/],
		[{ ...body, lastReference: 7 }, /"lastReference"/],
		[{ ...body, lastReference: ' ' }, /"lastReference"/]
	];
	for (const [raw, message] of cases) {
		assert.throws(
			() => parseExportRequest('banesco', raw),
			(error: unknown) => error instanceof SyncError && error.code === 'INVALID_INPUT' && message.test(error.message),
			`expected ${message} for ${JSON.stringify(raw)}`
		);
	}
});

test('findAnswer matches the question ignoring accents, case and punctuation', () => {
	const shown = 'Pregunta de seguridad: NOMBRE DE TU PRIMERA MASCOTA ? Respuesta';
	assert.equal(findAnswer(shown, body.securityAnswers), 'Firulais');
	assert.equal(findAnswer('¿Ciudad donde naciste?', body.securityAnswers), undefined);
});

test('findAnswer picks the shown question out of the whole stored set', () => {
	const set = [
		{ question: 'municipio de nacimiento', answer: 'A' },
		{ question: 'heroe de su infancia', answer: 'B' },
		{ question: 'nombre de su madre', answer: 'C' },
		{ question: 'segundo nombre de su madre', answer: 'D' }
	];
	assert.equal(findAnswer('¿Quién fue el héroe de su infancia?', set), 'B');
	assert.equal(findAnswer('...guiones bajos (_). Municipio de nacimiento', set), 'A');
	assert.equal(findAnswer('¿Segundo nombre de su madre?', set), 'D');
	assert.equal(findAnswer('¿Nombre de su madre?', set), 'C');
});
