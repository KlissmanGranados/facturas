import type { User } from '#lib/domain';

export const CODE_LENGTH = 6;

/** What the 2FA card offers: needs a verified email, can be set up, or is on (disable). */
export type MfaPanel = 'needs_email' | 'can_enable' | 'enabled';

export function mfaPanel(user: Pick<User, 'email' | 'emailVerified' | 'mfaEnabled'>): MfaPanel {
	if (user.mfaEnabled) return 'enabled';
	return user.email !== null && user.emailVerified ? 'can_enable' : 'needs_email';
}

/** Keeps the digits only, up to the code length. */
export function normalizeCode(value: string): string {
	return value.replace(/\D/g, '').slice(0, CODE_LENGTH);
}

export const isCode = (value: string): boolean => value.length === CODE_LENGTH && /^\d+$/.test(value);

/** Enabling needs the current password and the authenticator code. */
export const canEnableMfa = (password: string, code: string): boolean => password !== '' && isCode(code);

/** Disabling needs the current password and the code emailed to the user. */
export const canDisableMfa = (password: string, emailCode: string): boolean => password !== '' && isCode(emailCode);

/** Copies to the clipboard; false when unavailable or refused. */
export async function copyToClipboard(clipboard: Pick<Clipboard, 'writeText'> | undefined, text: string): Promise<boolean> {
	if (!clipboard) return false;
	try {
		await clipboard.writeText(text);
		return true;
	} catch {
		return false;
	}
}
