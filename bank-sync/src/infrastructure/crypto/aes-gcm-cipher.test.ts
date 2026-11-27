import assert from 'node:assert/strict';
import { createDecipheriv, randomBytes } from 'node:crypto';
import { test } from 'node:test';

import { AesGcmCipher, keyFromBase64 } from './aes-gcm-cipher.ts';

const key = randomBytes(32);
const cipher = new AesGcmCipher(key);

test('round trip with the same AAD', () => {
	const wire = cipher.encrypt('{"hello":"wörld"}', 'job:r1:1');
	assert.equal(cipher.decrypt(wire, 'job:r1:1'), '{"hello":"wörld"}');
});

test('wire format is base64(nonce12 || ciphertext || tag16) with a fresh nonce', () => {
	const one = cipher.encrypt('abc', 'a');
	const two = cipher.encrypt('abc', 'a');
	assert.notEqual(one, two);
	const bytes = Buffer.from(one, 'base64');
	assert.equal(bytes.length, 12 + 3 + 16);
	// Independent decryption following the documented layout.
	const decipher = createDecipheriv('aes-256-gcm', key, bytes.subarray(0, 12));
	decipher.setAAD(Buffer.from('a'));
	decipher.setAuthTag(bytes.subarray(bytes.length - 16));
	const plain = Buffer.concat([decipher.update(bytes.subarray(12, bytes.length - 16)), decipher.final()]);
	assert.equal(plain.toString('utf8'), 'abc');
});

test('a different AAD, a different key or tampered bytes are rejected', () => {
	const wire = cipher.encrypt('secret', 'job:r1:1');
	assert.throws(() => cipher.decrypt(wire, 'job:r1:2'));
	assert.throws(() => cipher.decrypt(wire, 'result:r1:1'));
	assert.throws(() => new AesGcmCipher(randomBytes(32)).decrypt(wire, 'job:r1:1'));
	const bytes = Buffer.from(wire, 'base64');
	for (const index of [0, 12, bytes.length - 1]) {
		const tampered = Buffer.from(bytes);
		tampered[index] ^= 1;
		assert.throws(() => cipher.decrypt(tampered.toString('base64'), 'job:r1:1'), `byte ${index}`);
	}
	assert.throws(() => cipher.decrypt('', 'job:r1:1'));
	assert.throws(() => cipher.decrypt(Buffer.alloc(20).toString('base64'), 'job:r1:1'));
	assert.throws(() => cipher.decrypt('%%%not base64%%%', 'job:r1:1'));
});

test('the key must be exactly 32 bytes of base64', () => {
	assert.deepEqual(keyFromBase64(key.toString('base64')), key);
	assert.throws(() => keyFromBase64(randomBytes(31).toString('base64')), /32 bytes/);
	assert.throws(() => keyFromBase64(randomBytes(33).toString('base64')), /32 bytes/);
	assert.throws(() => keyFromBase64(''), /32 bytes/);
	assert.throws(() => new AesGcmCipher(randomBytes(16)), /32 bytes/);
});
