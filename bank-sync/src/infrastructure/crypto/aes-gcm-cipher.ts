// Contract C2: AES-256-GCM, wire format base64(nonce[12] ‖ ciphertext ‖ tag[16]),
// with the message's identity (e.g. `job:{runId}:{attempt}`) as AAD.

import { createCipheriv, createDecipheriv, randomBytes } from 'node:crypto';

import type { PayloadCipher } from '../../application/ports.ts';

const KEY_BYTES = 32;
const NONCE_BYTES = 12;
const TAG_BYTES = 16;
const BASE64 = /^[A-Za-z0-9+/]+={0,2}$/;

/** Decodes BANK_SYNC_PAYLOAD_KEY; the message never includes the value. */
export function keyFromBase64(value: string): Buffer {
	const key = BASE64.test(value) ? Buffer.from(value, 'base64') : Buffer.alloc(0);
	if (key.length !== KEY_BYTES) {
		throw new Error(`BANK_SYNC_PAYLOAD_KEY must be base64 of exactly ${KEY_BYTES} bytes`);
	}
	return key;
}

export class AesGcmCipher implements PayloadCipher {
	readonly #key: Buffer;

	constructor(key: Buffer) {
		if (key.length !== KEY_BYTES) {
			throw new Error(`The payload key must be exactly ${KEY_BYTES} bytes`);
		}
		this.#key = Buffer.from(key);
	}

	encrypt(plaintext: string, aad: string): string {
		const nonce = randomBytes(NONCE_BYTES);
		const cipher = createCipheriv('aes-256-gcm', this.#key, nonce, { authTagLength: TAG_BYTES });
		cipher.setAAD(Buffer.from(aad, 'utf8'));
		const body = Buffer.concat([cipher.update(plaintext, 'utf8'), cipher.final()]);
		return Buffer.concat([nonce, body, cipher.getAuthTag()]).toString('base64');
	}

	decrypt(wire: string, aad: string): string {
		if (!BASE64.test(wire)) {
			throw new Error('Payload is not base64');
		}
		const bytes = Buffer.from(wire, 'base64');
		if (bytes.length < NONCE_BYTES + TAG_BYTES) {
			throw new Error('Payload is too short');
		}
		const decipher = createDecipheriv('aes-256-gcm', this.#key, bytes.subarray(0, NONCE_BYTES), {
			authTagLength: TAG_BYTES
		});
		decipher.setAAD(Buffer.from(aad, 'utf8'));
		decipher.setAuthTag(bytes.subarray(bytes.length - TAG_BYTES));
		const plain = Buffer.concat([
			decipher.update(bytes.subarray(NONCE_BYTES, bytes.length - TAG_BYTES)),
			decipher.final()
		]);
		return plain.toString('utf8');
	}
}
