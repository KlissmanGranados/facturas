import { describe, expect, it } from 'vitest';
import { AppError } from './errors';
import { LOGIN_START, afterError, challenged, emailSent, lostFactor, backToCode } from './login-flow';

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
});
