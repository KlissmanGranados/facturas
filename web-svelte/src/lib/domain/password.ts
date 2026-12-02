/** Mirrors the backend minimum (`PASSWORD_MIN_LEN`). */
export const PASSWORD_MIN_LEN = 8;

export type PasswordProblem = 'too_short' | 'mismatch';

/** The first problem of a new password with its confirmation, or null when it is acceptable. */
export function passwordProblem(password: string, confirm: string): PasswordProblem | null {
	if (Array.from(password).length < PASSWORD_MIN_LEN) return 'too_short';
	return password === confirm ? null : 'mismatch';
}

export interface PasswordChange {
	current: string;
	next: string;
	confirm: string;
}

export const emptyPasswordChange = (): PasswordChange => ({ current: '', next: '', confirm: '' });

/** The change is ready to send: the current password filled and the new one valid and different. */
export function passwordChangeProblem(change: PasswordChange): PasswordProblem | 'current_required' | 'same' | null {
	if (change.current === '') return 'current_required';
	const problem = passwordProblem(change.next, change.confirm);
	if (problem) return problem;
	return change.next === change.current ? 'same' : null;
}

export interface SetupDraft {
	token: string;
	username: string;
	displayName: string;
	password: string;
	confirm: string;
}

export const emptySetup = (): SetupDraft => ({ token: '', username: '', displayName: '', password: '', confirm: '' });

/** Required fields blank → their names (the form marks them); otherwise the password problem, if any. */
export function setupProblem(draft: SetupDraft): { blank: (keyof SetupDraft)[]; password: PasswordProblem | null } {
	const blank = (['token', 'username', 'displayName'] as const).filter((field) => draft[field].trim() === '');
	return { blank: [...blank], password: passwordProblem(draft.password, draft.confirm) };
}
