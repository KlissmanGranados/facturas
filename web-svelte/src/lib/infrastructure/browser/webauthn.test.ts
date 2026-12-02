import { describe, expect, it } from 'vitest';
import { AppError } from '#lib/application/errors';
import { base64urlToBytes, bytesToBase64url, creationOptionsFromJSON, credentialToJSON, mapWebAuthnError, requestOptionsFromJSON } from './webauthn';

describe('base64url', () => {
	it('round-trips bytes without padding or unsafe characters', () => {
		const bytes = new Uint8Array([251, 255, 190, 0, 1, 2]);
		const text = bytesToBase64url(bytes);
		expect(text).toBe('-_--AAEC');
		expect([...base64urlToBytes(text)]).toEqual([...bytes]);
	});

	it('decodes unpadded input of every length', () => {
		for (const length of [1, 2, 3, 4, 5]) {
			const bytes = Uint8Array.from({ length }, (_, index) => index + 200);
			const text = bytesToBase64url(bytes);
			expect(text).not.toMatch(/[=+/]/);
			expect([...base64urlToBytes(text)]).toEqual([...bytes]);
		}
	});
});

describe('options fallback', () => {
	it('decodes challenge, user id and excluded credentials of a creation', () => {
		const options = creationOptionsFromJSON({
			rp: { name: 'x' },
			challenge: 'AQID',
			user: { id: 'BAUG', name: 'ana', displayName: 'Ana' },
			excludeCredentials: [{ type: 'public-key', id: 'BwgJ' }],
			authenticatorSelection: { residentKey: 'required' }
		});
		expect([...new Uint8Array(options.challenge as ArrayBuffer)]).toEqual([1, 2, 3]);
		expect([...new Uint8Array(options.user.id as ArrayBuffer)]).toEqual([4, 5, 6]);
		expect([...new Uint8Array(options.excludeCredentials![0].id as ArrayBuffer)]).toEqual([7, 8, 9]);
		expect(options.authenticatorSelection).toEqual({ residentKey: 'required' });
		expect(options.user.name).toBe('ana');
	});

	it('decodes the challenge and allowed credentials of a request and tolerates their absence', () => {
		const options = requestOptionsFromJSON({ challenge: 'AQID', rpId: 'h', allowCredentials: [{ type: 'public-key', id: 'BAUG' }] });
		expect([...new Uint8Array(options.challenge as ArrayBuffer)]).toEqual([1, 2, 3]);
		expect([...new Uint8Array(options.allowCredentials![0].id as ArrayBuffer)]).toEqual([4, 5, 6]);
		expect(requestOptionsFromJSON({ challenge: 'AQID' }).allowCredentials).toBeUndefined();
	});
});

describe('credentialToJSON', () => {
	const buffer = (...bytes: number[]) => new Uint8Array(bytes).buffer;

	it('serializes a registration', () => {
		const credential = {
			id: 'abc',
			rawId: buffer(1, 2),
			type: 'public-key',
			authenticatorAttachment: 'platform',
			getClientExtensionResults: () => ({}),
			response: { attestationObject: buffer(3), clientDataJSON: buffer(4), getTransports: () => ['internal'] }
		} as unknown as PublicKeyCredential;
		expect(credentialToJSON(credential)).toEqual({
			id: 'abc',
			rawId: 'AQI',
			type: 'public-key',
			authenticatorAttachment: 'platform',
			clientExtensionResults: {},
			response: { attestationObject: 'Aw', clientDataJSON: 'BA', transports: ['internal'] }
		});
	});

	it('serializes an assertion', () => {
		const credential = {
			id: 'abc',
			rawId: buffer(1),
			type: 'public-key',
			getClientExtensionResults: () => ({}),
			response: { authenticatorData: buffer(5), clientDataJSON: buffer(6), signature: buffer(7), userHandle: null }
		} as unknown as PublicKeyCredential;
		const json = credentialToJSON(credential) as { response: Record<string, unknown> };
		expect(json.response).toEqual({ authenticatorData: 'BQ', clientDataJSON: 'Bg', signature: 'Bw', userHandle: undefined });
	});
});

describe('mapWebAuthnError', () => {
	it('maps a dismissed prompt to a cancelled error', () => {
		for (const name of ['NotAllowedError', 'AbortError']) {
			const error = mapWebAuthnError(Object.assign(new Error('x'), { name }));
			expect(error.isCancelled).toBe(true);
		}
	});

	it('maps anything else to a failure that keeps the reason', () => {
		const error = mapWebAuthnError(Object.assign(new Error('x'), { name: 'InvalidStateError' }));
		expect(error.isCancelled).toBe(false);
		expect(error.detail).toEqual({ kind: 'passkey_failed', reason: 'InvalidStateError' });
		expect(error.messageKey()[0]).toBe('err.passkey_exists');
		expect(mapWebAuthnError(new Error('boom')).messageKey()[0]).toBe('err.passkey_failed');
	});

	it('passes an AppError through', () => {
		const original = new AppError({ kind: 'no_session' });
		expect(mapWebAuthnError(original)).toBe(original);
	});
});
