export type Role = 'admin' | 'user';
export const ROLES: readonly Role[] = ['user', 'admin'];
/** `full` writes like the owner; `read` only browses. */
export type Permission = 'owner' | 'full' | 'read';
export type GrantLevel = 'read' | 'full';
export const GRANT_LEVELS: readonly GrantLevel[] = ['read', 'full'];

export function parseRole(value: string): Role {
	return value === 'admin' ? 'admin' : 'user';
}

export function parsePermission(value: string): Permission {
	return value === 'owner' ? 'owner' : value === 'full' ? 'full' : 'read';
}

export function parseGrantLevel(value: string): GrantLevel {
	return value === 'full' ? 'full' : 'read';
}

export interface UserSummary {
	id: number;
	username: string;
	displayName: string;
}

export interface User extends UserSummary {
	/** `admin` is a pure administrator (system only); `user` may also hold `adminGranted`. */
	role: Role;
	/** A regular user who was given administration rights. */
	adminGranted: boolean;
	/** Pure admin or granted: may open the Administration context. */
	canAdmin: boolean;
	disabled: boolean;
	/** The user must set a new password before anything else works. */
	mustChangePassword: boolean;
	createdAt: string;
	/** Address used to verify the account and to recover a lost second factor. */
	email: string | null;
	emailVerified: boolean;
	mfaEnabled: boolean;
	/** True when the user registered at least one passkey. */
	hasPasskeys: boolean;
}

export interface NewUser {
	username: string;
	displayName: string;
	password: string;
	role: Role;
}

export function newUser(): NewUser {
	return { username: '', displayName: '', password: '', role: 'user' };
}

/** A pure administrator: no business accounts, only the system administration. */
export function isPureAdmin(user: User): boolean {
	return user.role === 'admin';
}

export function userSummary(user: User): UserSummary {
	return { id: user.id, username: user.username, displayName: user.displayName };
}

export interface AccountAccess {
	owner: UserSummary;
	permission: Permission;
}

export function accountId(account: AccountAccess): number {
	return account.owner.id;
}

export function isWritable(account: AccountAccess): boolean {
	return account.permission === 'owner' || account.permission === 'full';
}

/** True for an account somebody else shares with the user (read or full). */
export function isShared(account: AccountAccess): boolean {
	return account.permission !== 'owner';
}

export interface Grant {
	reader: UserSummary;
	level: GrantLevel;
	createdAt: string;
}
