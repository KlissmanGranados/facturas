import { AppError } from '#lib/application/errors';
import type { PasskeyAuthenticator, PasskeyCredentialJson, PasskeyMediation, PasskeyOptions } from '#lib/application/ports';

type Json = Record<string, unknown>;

/** base64url (no padding) of raw bytes. */
export function bytesToBase64url(bytes: ArrayBuffer | Uint8Array): string {
	const view = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
	let binary = '';
	for (const byte of view) binary += String.fromCharCode(byte);
	return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

/** Raw bytes of a base64url (or plain base64) string, padded or not. */
export function base64urlToBytes(value: string): Uint8Array<ArrayBuffer> {
	const base64 = value.replace(/-/g, '+').replace(/_/g, '/');
	const binary = atob(base64.padEnd(Math.ceil(base64.length / 4) * 4, '='));
	const bytes = new Uint8Array(binary.length);
	for (let index = 0; index < binary.length; index++) bytes[index] = binary.charCodeAt(index);
	return bytes;
}

const isRecord = (value: unknown): value is Json => typeof value === 'object' && value !== null && !Array.isArray(value);

function withBuffer(source: Json, key: string): Json {
	const value = source[key];
	return typeof value === 'string' ? { ...source, [key]: base64urlToBytes(value) } : source;
}

function withDescriptors(source: Json, key: string): Json {
	const list = source[key];
	if (!Array.isArray(list)) return source;
	return { ...source, [key]: list.map((item) => (isRecord(item) ? withBuffer(item, 'id') : item)) };
}

/** Creation options with the base64url fields decoded: the fallback of `parseCreationOptionsFromJSON`. */
export function creationOptionsFromJSON(json: Json): PublicKeyCredentialCreationOptions {
	let options = withDescriptors(withBuffer(json, 'challenge'), 'excludeCredentials');
	if (isRecord(options.user)) options = { ...options, user: withBuffer(options.user, 'id') };
	return options as unknown as PublicKeyCredentialCreationOptions;
}

/** Request options with the base64url fields decoded: the fallback of `parseRequestOptionsFromJSON`. */
export function requestOptionsFromJSON(json: Json): PublicKeyCredentialRequestOptions {
	return withDescriptors(withBuffer(json, 'challenge'), 'allowCredentials') as unknown as PublicKeyCredentialRequestOptions;
}

const encode = (buffer: ArrayBuffer | null | undefined): string | undefined => (buffer ? bytesToBase64url(buffer) : undefined);

/** `credential.toJSON()` by hand: the fallback for browsers without it. */
export function credentialToJSON(credential: PublicKeyCredential): PasskeyCredentialJson {
	const response = credential.response;
	const base = {
		id: credential.id,
		rawId: bytesToBase64url(credential.rawId),
		type: credential.type,
		authenticatorAttachment: credential.authenticatorAttachment ?? undefined,
		clientExtensionResults: credential.getClientExtensionResults()
	};
	if ('attestationObject' in response) {
		const attestation = response as AuthenticatorAttestationResponse;
		return {
			...base,
			response: {
				attestationObject: encode(attestation.attestationObject),
				clientDataJSON: encode(attestation.clientDataJSON),
				transports: attestation.getTransports?.() ?? []
			}
		};
	}
	const assertion = response as AuthenticatorAssertionResponse;
	return {
		...base,
		response: {
			authenticatorData: encode(assertion.authenticatorData),
			clientDataJSON: encode(assertion.clientDataJSON),
			signature: encode(assertion.signature),
			userHandle: encode(assertion.userHandle)
		}
	};
}

/** Maps what a WebAuthn call threw: a dismissed prompt becomes `cancelled`, anything else `passkey_failed`. */
export function mapWebAuthnError(error: unknown): AppError {
	if (error instanceof AppError) return error;
	const name = typeof error === 'object' && error !== null && 'name' in error ? String((error as { name: unknown }).name) : '';
	if (name === 'NotAllowedError' || name === 'AbortError') return new AppError({ kind: 'cancelled' });
	return new AppError({ kind: 'passkey_failed', reason: name || (error instanceof Error ? error.message : String(error)) });
}

interface PublicKeyStatics {
	parseCreationOptionsFromJSON?: (json: Json) => PublicKeyCredentialCreationOptions;
	parseRequestOptionsFromJSON?: (json: Json) => PublicKeyCredentialRequestOptions;
	isUserVerifyingPlatformAuthenticatorAvailable?: () => Promise<boolean>;
	isConditionalMediationAvailable?: () => Promise<boolean>;
	signalUnknownCredential?: (options: { rpId: string; credentialId: string }) => Promise<void>;
}

/** The browser's WebAuthn API behind the application port. */
export class BrowserPasskeys implements PasskeyAuthenticator {
	private get statics(): PublicKeyStatics | null {
		return typeof PublicKeyCredential === 'undefined' ? null : (PublicKeyCredential as unknown as PublicKeyStatics);
	}

	isSupported(): boolean {
		return this.statics !== null && typeof navigator !== 'undefined' && !!navigator.credentials && typeof navigator.credentials.create === 'function';
	}

	async platformAvailable(): Promise<boolean> {
		return this.probe('isUserVerifyingPlatformAuthenticatorAvailable');
	}

	async conditionalAvailable(): Promise<boolean> {
		return this.probe('isConditionalMediationAvailable');
	}

	async create(options: PasskeyOptions): Promise<PasskeyCredentialJson> {
		const statics = this.statics;
		if (!statics) throw new AppError({ kind: 'passkey_failed', reason: 'unsupported' });
		try {
			const publicKey = statics.parseCreationOptionsFromJSON ? statics.parseCreationOptionsFromJSON(options.publicKey) : creationOptionsFromJSON(options.publicKey);
			const credential = await navigator.credentials.create({ publicKey });
			return this.toJSON(credential);
		} catch (error) {
			throw mapWebAuthnError(error);
		}
	}

	async get(options: PasskeyOptions, mediation?: PasskeyMediation, signal?: AbortSignal): Promise<PasskeyCredentialJson> {
		const statics = this.statics;
		if (!statics) throw new AppError({ kind: 'passkey_failed', reason: 'unsupported' });
		try {
			const publicKey = statics.parseRequestOptionsFromJSON ? statics.parseRequestOptionsFromJSON(options.publicKey) : requestOptionsFromJSON(options.publicKey);
			const credential = await navigator.credentials.get({ publicKey, mediation, signal });
			return this.toJSON(credential);
		} catch (error) {
			throw mapWebAuthnError(error);
		}
	}

	async signalUnknown(credentialId: string, rpId: string = location.hostname): Promise<void> {
		try {
			await this.statics?.signalUnknownCredential?.({ rpId, credentialId });
		} catch {
			// Best effort: the signal API is optional and may refuse.
		}
	}

	private toJSON(credential: Credential | null): PasskeyCredentialJson {
		if (!(credential instanceof PublicKeyCredential)) throw new AppError({ kind: 'cancelled' });
		const native = credential as PublicKeyCredential & { toJSON?: () => unknown };
		return typeof native.toJSON === 'function' ? (native.toJSON() as unknown as PasskeyCredentialJson) : credentialToJSON(credential);
	}

	private async probe(name: 'isUserVerifyingPlatformAuthenticatorAvailable' | 'isConditionalMediationAvailable'): Promise<boolean> {
		const check = this.statics?.[name];
		if (!this.isSupported() || !check) return false;
		try {
			return await check.call(PublicKeyCredential);
		} catch {
			return false;
		}
	}
}
