export type Role = 'admin' | 'user';
export const ROLES: readonly Role[] = ['user', 'admin'];
export type Permission = 'owner' | 'read';

export function parseRole(value: string): Role {
	return value === 'admin' ? 'admin' : 'user';
}

export function parsePermission(value: string): Permission {
	return value === 'owner' ? 'owner' : 'read';
}

export interface UserSummary {
	id: number;
	username: string;
	displayName: string;
}

export interface User extends UserSummary {
	role: Role;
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

export function isAdmin(user: User): boolean {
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
	return account.permission === 'owner';
}

export interface Grant {
	reader: UserSummary;
	createdAt: string;
}
