import { describe, expect, it } from 'vitest';
import { AppError } from './errors';
import { LOGIN_START, afterError, afterPasskeyError, backToCode, challenged, emailSent, entryState, lostFactor, usePassword } from './login-flow';

const challenge = { mfaRequired: true as const, mfaToken: 'm1', mfaExpiresAt: '' };

describe('login flow', () => {
	it('starts at the password step', () => {
		expect(LOGIN_START).toEqual({ step: 'password', expired: false });
	});

	it('goes password -> code on a challenge', () => {
		expect(challenged(challenge)).toEqual({ step: 'code', token: 'm1' });
	});

	it('goes code -> recovery (not sent) -> recovery sent with the hint', () => {
		const code = challenged(challenge);
		const lost = lostFactor(code);
		expect(lost).toEqual({ step: 'recovery', token: 'm1', hint: null });
		expect(emailSent(lost, 'a***@x.co')).toEqual({ step: 'recovery', token: 'm1', hint: 'a***@x.co' });
		expect(backToCode(lost)).toEqual({ step: 'code', token: 'm1' });
	});

	it('ignores transitions from the wrong step', () => {
		expect(lostFactor(LOGIN_START)).toBe(LOGIN_START);
		expect(emailSent(LOGIN_START, 'h')).toBe(LOGIN_START);
		expect(backToCode(LOGIN_START)).toBe(LOGIN_START);
	});

	it('returns to the password step flagged as expired when the mfa token is invalid', () => {
		const state = challenged(challenge);
		const error = new AppError({ kind: 'unauthorized', message: 'x', code: 'mfa.token_invalid' });
		expect(afterError(state, error)).toEqual({ step: 'password', expired: true });
	});

	it('keeps the step on a wrong code or other errors', () => {
		const state = challenged(challenge);
		expect(afterError(state, new AppError({ kind: 'server', status: 422, code: 'mfa.code_invalid', message: 'x' }))).toBe(state);
		expect(afterError(state, new AppError({ kind: 'transport', detail: 'down' }))).toBe(state);
	});

	describe('passkey step', () => {
		const passkey = { step: 'passkey' as const, username: 'ana' };

		it('opens on the passkey step only with a hint and WebAuthn support', () => {
			expect(entryState({ username: 'ana' }, true)).toEqual(passkey);
			expect(entryState({ username: 'ana' }, false)).toBe(LOGIN_START);
			expect(entryState(null, true)).toBe(LOGIN_START);
		});

		it('«use password» goes to the password step prefilled with the hinted username', () => {
			expect(usePassword(passkey)).toEqual({ step: 'password', expired: false, username: 'ana' });
			expect(usePassword(LOGIN_START)).toBe(LOGIN_START);
		});

		it('stays silent on the passkey step when the user cancels', () => {
			expect(afterPasskeyError(passkey, new AppError({ kind: 'cancelled' }))).toBe(passkey);
		});

		it('falls back to the password step on any other error, including an unknown credential', () => {
			const expected = { step: 'password', expired: false, username: 'ana' };
			expect(afterPasskeyError(passkey, new AppError({ kind: 'passkey_failed', reason: 'x' }))).toEqual(expected);
			expect(afterPasskeyError(passkey, new AppError({ kind: 'unauthorized', message: 'x', code: 'passkey.unknown_credential' }))).toEqual(expected);
			expect(afterPasskeyError(passkey, new AppError({ kind: 'server', status: 422, code: 'passkey.challenge_invalid', message: 'x' }))).toEqual(expected);
		});

		it('leaves the other steps alone', () => {
			const state = challenged(challenge);
			expect(afterPasskeyError(state, new AppError({ kind: 'passkey_failed', reason: 'x' }))).toBe(state);
			expect(afterPasskeyError(LOGIN_START, new AppError({ kind: 'passkey_failed', reason: 'x' }))).toBe(LOGIN_START);
		});
	});

	it('opens on the password step with the hinted username when the passkey was refused in this tab', () => {
		expect(entryState({ username: 'ana' }, true, true)).toEqual({ step: 'password', expired: false, username: 'ana' });
		expect(entryState({ username: 'ana' }, true, false)).toEqual({ step: 'passkey', username: 'ana' });
		expect(entryState(null, true, true)).toEqual(LOGIN_START);
	});
});
