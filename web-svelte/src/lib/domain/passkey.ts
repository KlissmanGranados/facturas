/** A passkey registered by the signed-in user (one per device or password manager). */
export interface Passkey {
	id: string;
	name: string;
	createdAt: string;
	/** Null until the passkey signs in for the first time. */
	lastUsedAt: string | null;
}

export const PASSKEY_NAME_MAX = 60;
