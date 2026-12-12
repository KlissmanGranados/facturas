import {
	accountId,
	isPureAdmin,
	defaultSettings,
	isWritable,
	userSummary,
	type AccountAccess,
	type AppSettings,
	type Locale,
	type User
} from '#lib/domain';
import type {
	AccountPort,
	AuthPort,
	ConnectionPort,
	LoginResult,
	MfaChallenge,
	MfaEmailSent,
	SessionGrant,
	SettingsPort
} from './ports';

/** The one place that decides whether two account values are the same account: by id, never by object. */
export function sameAccountId(a: AccountAccess | null | undefined, b: AccountAccess | null | undefined): boolean {
	return !!a && !!b && accountId(a) === accountId(b);
}

/** The same account with the same permission and owner details: nothing a view could show differs. */
export function sameAccess(a: AccountAccess | null | undefined, b: AccountAccess | null | undefined): boolean {
	return (
		!!a &&
		!!b &&
		sameAccountId(a, b) &&
		a.permission === b.permission &&
		a.owner.username === b.owner.username &&
		a.owner.displayName === b.owner.displayName
	);
}

/** A signed-in session ready to be installed; `mfaReset` is set after an email recovery. */
export interface Granted {
	session: Session;
	settings: AppSettings;
	token: string;
	expiresAt: string;
	mfaReset: boolean;
}

export type LoginOutcome = Granted | MfaChallenge;

/** The signed-in user, the accounts they can open and the active one. */
export class Session {
	accounts: AccountAccess[] = [];
	private activeIndex = 0;

	constructor(
		public user: User,
		public expiresAt: string,
		accounts: AccountAccess[]
	) {
		this.setAccounts(accounts);
	}

	/** Keeps the own account first and the active one selected when still present. */
	setAccounts(accounts: AccountAccess[]): void {
		const previous = this.accounts[this.activeIndex] ? accountId(this.accounts[this.activeIndex]) : null;
		const ownId = this.user.id;
		let list = [...accounts];
		// A pure administrator has no business account: the list stays empty.
		if (!this.pureAdmin && !list.some((a) => accountId(a) === ownId && a.permission === 'owner')) {
			list = list.filter((a) => accountId(a) !== ownId);
			list.unshift({ owner: userSummary(this.user), permission: 'owner' });
		}
		if (this.pureAdmin) list = [];
		// An account that did not change keeps its object, so what depends on it does not run again for nothing.
		list = list.map((item) => this.accounts.find((previousItem) => sameAccess(previousItem, item)) ?? item);
		this.accounts = list;
		const kept = previous === null ? -1 : list.findIndex((a) => accountId(a) === previous);
		this.activeIndex = kept >= 0 ? kept : this.ownIndex();
	}

	private ownIndex(): number {
		return Math.max(
			this.accounts.findIndex((a) => accountId(a) === this.user.id),
			0
		);
	}

	/** The user has no business accounts and works in Administration only. */
	get pureAdmin(): boolean {
		return isPureAdmin(this.user);
	}

	/** The active account; for a pure administrator a placeholder of their own (never used for data). */
	get active(): AccountAccess {
		return this.accounts[this.activeIndex] ?? this.placeholder();
	}

	get own(): AccountAccess {
		return this.accounts[this.ownIndex()] ?? this.placeholder();
	}

	private placeholder(): AccountAccess {
		return { owner: userSummary(this.user), permission: 'owner' };
	}

	get isOwnActive(): boolean {
		return accountId(this.active) === this.user.id;
	}

	get canWrite(): boolean {
		return isWritable(this.active);
	}

	/** May open the Administration context (pure administrator or granted). */
	get canAdmin(): boolean {
		return this.user.canAdmin;
	}

	select(id: number): boolean {
		const index = this.accounts.findIndex((a) => accountId(a) === id);
		if (index < 0) return false;
		this.activeIndex = index;
		return true;
	}

	sharedWithMe(): AccountAccess[] {
		return this.accounts.filter((a) => a.permission !== 'owner');
	}
}

export function effectiveLocale(loginChoice: Locale, ownSettings?: AppSettings | null): Locale {
	return ownSettings?.locale ?? loginChoice;
}

/** How long a sign-out waits for the server to confirm the revoke before it goes ahead locally. */
export const REVOKE_WAIT_MS = 5000;

export class AuthService {
	constructor(
		private readonly connection: ConnectionPort,
		private readonly auth: AuthPort,
		private readonly accounts: AccountPort,
		private readonly settings: SettingsPort
	) {}

	/** First step: a session, or the challenge of an account with 2FA (no token is installed then). */
	async login(username: string, password: string, locale: Locale): Promise<LoginOutcome> {
		this.connection.setLocale(locale);
		this.connection.setToken(null);
		const login = await this.auth.login(username.trim(), password);
		if ('mfaRequired' in login) return login;
		return this.open(login, locale);
	}

	/** Second step with the authenticator code. */
	async loginMfa(mfaToken: string, code: string, locale: Locale): Promise<Granted> {
		this.connection.setToken(null);
		return this.open(await this.auth.loginMfa(mfaToken, code), locale);
	}

	/** Emails the recovery code of the pending login. */
	sendMfaEmail(mfaToken: string): Promise<MfaEmailSent> {
		return this.auth.sendMfaEmail(mfaToken);
	}

	/** Second step with the emailed code; `mfaReset` tells 2FA was switched off. */
	async recoverMfa(mfaToken: string, code: string, locale: Locale): Promise<Granted> {
		this.connection.setToken(null);
		return this.open(await this.auth.recoverMfa(mfaToken, code), locale);
	}

	/** Adopts a login answered by another route (a passkey): installs the token and loads the session. */
	async open(login: LoginResult & { mfaReset?: boolean }, locale: Locale): Promise<Granted> {
		this.connection.setToken(login.token);
		try {
			const { session, settings } = await this.load(login.user, login.expiresAt, locale);
			this.connection.setLocale(effectiveLocale(locale, settings));
			return { session, settings, token: login.token, expiresAt: login.expiresAt, mfaReset: login.mfaReset === true };
		} catch (error) {
			this.connection.setToken(null);
			throw error;
		}
	}

	/** Rebuilds the session of a stored token (after a page reload). */
	async resume(token: string, expiresAt: string, locale: Locale): Promise<{ session: Session; settings: AppSettings }> {
		this.connection.setLocale(locale);
		this.connection.setToken(token);
		try {
			const user = await this.auth.me();
			const loaded = await this.load(user, expiresAt, locale);
			this.connection.setLocale(effectiveLocale(locale, loaded.settings));
			return loaded;
		} catch (error) {
			this.connection.setToken(null);
			throw error;
		}
	}

	/**
	 * A pure administrator has no business data and a user who must change the password can call nothing else yet:
	 * both start with default settings (in the chosen language) and no account list.
	 */
	private async load(user: User, expiresAt: string, locale: Locale): Promise<{ session: Session; settings: AppSettings }> {
		if (isPureAdmin(user) || user.mustChangePassword) {
			return { session: new Session(user, expiresAt, []), settings: { ...defaultSettings(), locale } };
		}
		// The settings only need the user id, so they do not wait for the account list.
		const [accounts, settings] = await Promise.all([this.accounts.accounts(), this.settings.getSettings(user.id)]);
		return { session: new Session(user, expiresAt, accounts), settings };
	}

	/** Sets the own password; the answer is the user without the forced-change flag. */
	changePassword(currentPassword: string, newPassword: string): Promise<User> {
		return this.auth.changePassword(currentPassword, newPassword);
	}

	/** After a forced password change: loads what the blocked start skipped. */
	async completeStart(session: Session, user: User, locale: Locale): Promise<AppSettings> {
		session.user = user;
		const loaded = await this.load(user, session.expiresAt, locale);
		session.setAccounts(loaded.session.accounts);
		this.connection.setLocale(effectiveLocale(locale, loaded.settings));
		return loaded.settings;
	}

	async refreshAccounts(session: Session): Promise<void> {
		session.setAccounts(await this.accounts.accounts());
	}

	setLocale(locale: Locale): void {
		this.connection.setLocale(locale);
	}

	/** Asks for a renewed token without installing it: the caller checks whose it is, then `adopt`s it. */
	refresh(): Promise<SessionGrant> {
		return this.auth.refresh();
	}

	/** Installs a token another tab renewed. */
	adopt(token: string): void {
		this.connection.setToken(token);
	}

	/**
	 * Revokes the session on the server (best effort) and forgets the token. The local sign-out does not wait longer than
	 * `REVOKE_WAIT_MS` for the server: a late answer or failure of the revoke changes nothing.
	 */
	async logout(): Promise<void> {
		let timer: ReturnType<typeof setTimeout> | undefined;
		const bound = new Promise<void>((done) => (timer = setTimeout(done, REVOKE_WAIT_MS)));
		try {
			// A failure after the bound is swallowed here too, so it never surfaces as an unhandled rejection.
			await Promise.race([this.auth.logout().catch(() => {}), bound]);
		} finally {
			clearTimeout(timer);
		}
		this.forget();
	}

	/** Forgets the token without telling the server (it already refused it). */
	forget(): void {
		this.connection.setToken(null);
	}
}
