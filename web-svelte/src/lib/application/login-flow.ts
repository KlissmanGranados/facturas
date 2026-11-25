import type { AppError } from './errors';
import type { MfaChallenge } from './ports';

/** Steps of the sign-in form: password, authenticator code, or email recovery of a lost second factor. */
export type LoginState =
	| { step: 'password'; expired: boolean }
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
