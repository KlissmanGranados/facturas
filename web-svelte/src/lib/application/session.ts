import {
	accountId,
	isAdmin,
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
		if (!list.some((a) => accountId(a) === ownId && a.permission === 'owner')) {
			list = list.filter((a) => accountId(a) !== ownId);
			list.unshift({ owner: userSummary(this.user), permission: 'owner' });
		}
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

	get active(): AccountAccess {
		return this.accounts[this.activeIndex];
	}

	get own(): AccountAccess {
		return this.accounts[this.ownIndex()];
	}

	get isOwnActive(): boolean {
		return accountId(this.active) === this.user.id;
	}

	get canWrite(): boolean {
		return isWritable(this.active);
	}

	get isAdmin(): boolean {
		return isAdmin(this.user);
	}

	select(id: number): boolean {
		const index = this.accounts.findIndex((a) => accountId(a) === id);
		if (index < 0) return false;
		this.activeIndex = index;
		return true;
	}

	sharedWithMe(): AccountAccess[] {
		return this.accounts.filter((a) => a.permission === 'read');
	}
}

export function effectiveLocale(loginChoice: Locale, ownSettings?: AppSettings | null): Locale {
	return ownSettings?.locale ?? loginChoice;
}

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
			const { session, settings } = await this.load(login.user, login.expiresAt);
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
			const loaded = await this.load(user, expiresAt);
			this.connection.setLocale(effectiveLocale(locale, loaded.settings));
			return loaded;
		} catch (error) {
			this.connection.setToken(null);
			throw error;
		}
	}

	private async load(user: User, expiresAt: string): Promise<{ session: Session; settings: AppSettings }> {
		const session = new Session(user, expiresAt, await this.accounts.accounts());
		const settings = await this.settings.getSettings(session.user.id);
		return { session, settings };
	}

	async refreshAccounts(session: Session): Promise<void> {
		session.setAccounts(await this.accounts.accounts());
	}

	setLocale(locale: Locale): void {
		this.connection.setLocale(locale);
	}

	/** Renews the token and installs it for the next requests. */
	async refresh(): Promise<SessionGrant> {
		const grant = await this.auth.refresh();
		this.connection.setToken(grant.token);
		return grant;
	}

	/** Installs a token another tab renewed. */
	adopt(token: string): void {
		this.connection.setToken(token);
	}

	/** Revokes the session on the server (best effort) and forgets the token. */
	async logout(): Promise<void> {
		try {
			await this.auth.logout();
		} catch {
			/* offline or already revoked: the client forgets the token anyway */
		}
		this.forget();
	}

	/** Forgets the token without telling the server (it already refused it). */
	forget(): void {
		this.connection.setToken(null);
	}
}
