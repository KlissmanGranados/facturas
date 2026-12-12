import { PASSKEY_NAME_MAX, type Passkey } from '#lib/domain';
import { AppError } from './errors';
import type { LoginResult, PasskeyAuthenticator, PasskeyChallenge, PasskeyMediation, PasskeyPort } from './ports';

/** Whether to offer a passkey right after a password login: only when it can work and nobody declined it. */
export function shouldOfferPasskey(input: { hasPasskeys: boolean; supported: boolean; platformAvailable: boolean; dismissed: boolean }): boolean {
	return !input.hasPasskeys && input.supported && input.platformAvailable && !input.dismissed;
}

/** A name for the passkey derived from the browser's user agent, e.g. "Chrome · Android". */
export function deviceName(userAgent: string): string {
	const system = /Android/i.test(userAgent)
		? 'Android'
		: /iPhone/i.test(userAgent)
			? 'iPhone'
			: /iPad/i.test(userAgent)
				? 'iPad'
				: /Windows/i.test(userAgent)
					? 'Windows'
					: /Mac OS X|Macintosh/i.test(userAgent)
						? 'Mac'
						: /CrOS/i.test(userAgent)
							? 'ChromeOS'
							: /Linux/i.test(userAgent)
								? 'Linux'
								: '';
	const browser = /Edg(?:e|A|iOS)?\//.test(userAgent)
		? 'Edge'
		: /OPR\/|Opera/.test(userAgent)
			? 'Opera'
			: /Firefox\/|FxiOS\//.test(userAgent)
				? 'Firefox'
				: /Chrome\/|CriOS\//.test(userAgent)
					? 'Chrome'
					: /Safari\//.test(userAgent)
						? 'Safari'
						: '';
	const name = [browser, system].filter(Boolean).join(' · ');
	return (name || 'Passkey').slice(0, PASSKEY_NAME_MAX);
}

/** Registers, lists, removes and signs in with passkeys. */
export class PasskeyService {
	constructor(
		private readonly api: PasskeyPort,
		readonly authenticator: PasskeyAuthenticator
	) {}

	list(): Promise<Passkey[]> {
		return this.api.listPasskeys();
	}

	/** Re-checks the password, asks the browser for a new credential and stores it. Any failed finish needs a new start. */
	async register(password: string, name: string): Promise<Passkey> {
		const { challengeId, options } = await this.api.passkeyRegisterStart(password);
		const credential = await this.authenticator.create(options);
		return this.api.passkeyRegisterFinish(challengeId, name.trim(), credential);
	}

	remove(id: string): Promise<void> {
		return this.api.deletePasskey(id);
	}

	/** First half of a sign-in: asks the server for a single-use challenge (it lives a few minutes). */
	startSignIn(): Promise<PasskeyChallenge> {
		return this.api.passkeyLoginStart();
	}

	/**
	 * Second half: asks the browser (synchronously, so a tap handler keeps its user gesture) and finishes with the server.
	 * The answer is the same as a password login's.
	 */
	async finishSignIn(challenge: PasskeyChallenge, mediation?: PasskeyMediation, signal?: AbortSignal): Promise<LoginResult> {
		const credential = await this.authenticator.get(challenge.options, mediation, signal);
		try {
			return await this.api.passkeyLoginFinish(challenge.challengeId, credential);
		} catch (error) {
			// The server does not know this credential: tell the authenticator so it stops offering it.
			if (error instanceof AppError && error.hasCode('passkey.unknown_credential')) {
				const rpId = challenge.options.publicKey.rpId;
				if (typeof rpId === 'string') await this.authenticator.signalUnknown(String(credential.id), rpId);
				else await this.authenticator.signalUnknown(String(credential.id));
			}
			throw error;
		}
	}

	/** Usernameless sign-in: a challenge, then the browser and the finish. */
	async signIn(mediation?: PasskeyMediation, signal?: AbortSignal): Promise<LoginResult> {
		return this.finishSignIn(await this.startSignIn(), mediation, signal);
	}
}
