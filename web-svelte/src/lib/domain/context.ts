import type { User } from './account';
import { isPureAdmin } from './account';

/** `business` works on an account; `admin` is the system Administration (no account data). */
export type AppContext = 'business' | 'admin';

/**
 * The context to start in. A pure administrator has no business accounts, so it is always `admin`; a user with
 * granted rights resumes the stored choice; everyone else is `business`.
 */
export function initialContext(user: User, stored: string | null): AppContext {
	if (isPureAdmin(user)) return 'admin';
	return user.canAdmin && stored === 'admin' ? 'admin' : 'business';
}

/** Whether the Administration context is open to this user. */
export function canEnterAdmin(user: User | null): boolean {
	return user !== null && user.canAdmin;
}

/** Whether business accounts exist for this user (a pure administrator has none). */
export function hasBusinessAccounts(user: User | null): boolean {
	return user !== null && !isPureAdmin(user);
}
