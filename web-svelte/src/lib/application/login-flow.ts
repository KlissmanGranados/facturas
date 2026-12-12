import type { AppError } from './errors';
import type { MfaChallenge } from './ports';

/** Steps of the sign-in form: password, authenticator code, or email recovery of a lost second factor. */
export type LoginState =
	/** `username` prefills the form when it comes from the passkey step. */
	| { step: 'password'; expired: boolean; username?: string }
	/** Sign in with the passkey remembered on this device; `username` only greets the user. */
	| { step: 'passkey'; username: string }
	| { step: 'code'; token: string }
	/** `hint` is the masked address once the recovery code was sent. */
	| { step: 'recovery'; token: string; hint: string | null };

export const LOGIN_START: LoginState = { step: 'password', expired: false };

export const challenged = (challenge: MfaChallenge): LoginState => ({ step: 'code', token: challenge.mfaToken });

export function lostFactor(state: LoginState): LoginState {
	return state.step === 'code' ? { step: 'recovery', token: state.token, hint: null } : state;
}

export function emailSent(state: LoginState, hint: string): LoginState {
	return state.step === 'recovery' ? { ...state, hint } : state;
}

export function backToCode(state: LoginState): LoginState {
	return state.step === 'recovery' ? { step: 'code', token: state.token } : state;
}

/** An invalid or expired MFA token sends the user back to the password step; anything else stays. */
export function afterError(state: LoginState, error: AppError): LoginState {
	return state.step !== 'password' && error.hasCode('mfa.token_invalid') ? { step: 'password', expired: true } : state;
}

/**
 * The first step: the passkey one when this device remembers a passkey and can use it, else the password form.
 * A passkey refused earlier in this tab («Use password», sign-out) opens the password form with the hinted username.
 */
export function entryState(hint: { username: string } | null, supported: boolean, refused = false): LoginState {
	if (!hint || !supported) return LOGIN_START;
	return refused ? { step: 'password', expired: false, username: hint.username } : { step: 'passkey', username: hint.username };
}

/** «Use password»: the password form with the hinted username. */
export function usePassword(state: LoginState): LoginState {
	return state.step === 'passkey' ? { step: 'password', expired: false, username: state.username } : state;
}

/** A dismissed passkey prompt keeps the passkey step (the user may tap again); any other failure shows the password form. */
export function afterPasskeyError(state: LoginState, error: AppError): LoginState {
	return state.step === 'passkey' && !error.isCancelled ? usePassword(state) : state;
}
