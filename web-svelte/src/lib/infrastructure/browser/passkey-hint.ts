/** What this device remembers about passkeys, in localStorage. Every access is guarded: storage may be missing or throw. */
const HINT_KEY = 'facturador.passkey_hint';
const DISMISSED_KEY = 'facturador.passkey_offer_dismissed';
/** Lives in the tab storage (sessionStorage): a refused passkey is remembered for this tab only. */
const REFUSED_KEY = 'facturador.passkey_refused';

type StoragePort = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;

export interface PasskeyHint {
	username: string;
}

export class PasskeyHintStore {
	constructor(
		private readonly storage: StoragePort | null,
		private readonly tab: StoragePort | null = null
	) {}

	/** The account that last registered or used a passkey on this device. */
	get(): PasskeyHint | null {
		try {
			const raw = this.storage?.getItem(HINT_KEY);
			if (!raw) return null;
			const parsed: unknown = JSON.parse(raw);
			const username = typeof parsed === 'object' && parsed !== null ? (parsed as { username?: unknown }).username : undefined;
			return typeof username === 'string' && username !== '' ? { username } : null;
		} catch {
			return null;
		}
	}

	set(username: string): void {
		try {
			this.storage?.setItem(HINT_KEY, JSON.stringify({ username }));
		} catch {
			// Storage unavailable: the login simply opens on the password step.
		}
	}

	clear(): void {
		try {
			this.storage?.removeItem(HINT_KEY);
		} catch {
			// Nothing to clear.
		}
	}

	/** Forgets the hint when it names `username` (the last passkey of that user was deleted). */
	clearFor(username: string): void {
		if (this.get()?.username === username) this.clear();
	}

	/** True when the user chose the password over the passkey in this tab (or signed out explicitly). */
	refused(): boolean {
		try {
			return this.tab?.getItem(REFUSED_KEY) === '1';
		} catch {
			return false;
		}
	}

	refuse(): void {
		try {
			this.tab?.setItem(REFUSED_KEY, '1');
		} catch {
			// Tab storage unavailable: the refusal only lasts until the page reloads.
		}
	}

	clearRefusal(): void {
		try {
			this.tab?.removeItem(REFUSED_KEY);
		} catch {
			// Nothing to clear.
		}
	}

	/** True when the user already answered «Not now» to the passkey offer for this account on this device. */
	offerDismissed(username: string): boolean {
		return this.dismissedList().includes(username);
	}

	dismissOffer(username: string): void {
		const list = this.dismissedList();
		if (list.includes(username)) return;
		try {
			this.storage?.setItem(DISMISSED_KEY, JSON.stringify([...list, username]));
		} catch {
			// Storage unavailable: the offer may show again next time.
		}
	}

	private dismissedList(): string[] {
		try {
			const raw = this.storage?.getItem(DISMISSED_KEY);
			const parsed: unknown = raw ? JSON.parse(raw) : [];
			return Array.isArray(parsed) ? parsed.filter((item): item is string => typeof item === 'string') : [];
		} catch {
			return [];
		}
	}
}
