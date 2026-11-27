import { createHash } from 'node:crypto';
import { mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

/**
 * Chromium stores typed form values (username, security answers) in plain
 * text: autocomplete history in "Web Data" unless these prefs are off, and
 * session-restore state in "Sessions/" regardless of prefs.
 */
const PRIVACY_PREFS = {
	autofill: { enabled: false, profile_enabled: false, credit_card_enabled: false },
	profile: { password_manager_enabled: false },
	credentials_enable_service: false
};

const SESSION_DIRS = ['Sessions', 'Sessions_Encrypted'];

type Json = Record<string, unknown>;

function isObject(value: unknown): value is Json {
	return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function deepMerge(base: Json, override: Json): Json {
	const merged: Json = { ...base };
	for (const [key, value] of Object.entries(override)) {
		merged[key] = isObject(value) && isObject(base[key]) ? deepMerge(base[key], value) : value;
	}
	return merged;
}

/**
 * One persistent browser profile per bank user. Keeping it lets the bank
 * recognize the device (its cookies) and skip security questions. The
 * directory name is a hash, so usernames never appear in paths, and form
 * values are kept out of the profile's files.
 */
export class BrowserProfiles {
	readonly #root: string;

	constructor(root: string) {
		this.#root = root;
	}

	/** Creates or reuses the profile and applies the privacy prefs before a launch. */
	async prepare(bank: string, username: string): Promise<string> {
		const key = createHash('sha256').update(`${bank}\0${username}`).digest('hex').slice(0, 32);
		const dir = join(this.#root, bank, key);
		await mkdir(join(dir, 'Default'), { recursive: true, mode: 0o700 });
		const prefsPath = join(dir, 'Default', 'Preferences');
		let current: Json = {};
		try {
			const parsed: unknown = JSON.parse(await readFile(prefsPath, 'utf8'));
			current = isObject(parsed) ? parsed : {};
		} catch {
			// Missing or unreadable: Chromium recreates the rest.
		}
		await writeFile(prefsPath, JSON.stringify(deepMerge(current, PRIVACY_PREFS)), { mode: 0o600 });
		await this.scrub(dir);
		return dir;
	}

	/**
	 * Deletes session-restore state, which holds typed form values. Newer
	 * Chromium writes "Sessions_Encrypted", but with the basic password store
	 * used here its key is well known, so it is no safer. Run after the browser closes.
	 */
	async scrub(dir: string): Promise<void> {
		for (const name of SESSION_DIRS) {
			await rm(join(dir, 'Default', name), { recursive: true, force: true });
		}
	}
}
