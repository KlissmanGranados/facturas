/** How long a cached list answer is reused: short enough that another device's change shows up soon. */
export const LIST_CACHE_TTL_MS = 30_000;

export interface ListCacheOptions<A> {
	/** Methods whose answer is reused; their first argument is the account id, so an answer is never shared between accounts. */
	reads: readonly (keyof A & string)[];
	/** Methods that change what cached answers hold, each with the reads whose answers it drops, before it runs and when it ends. */
	writes: Readonly<Partial<Record<keyof A & string, readonly (keyof A & string)[]>>>;
	ttlMs?: number;
	now?: () => number;
}

export interface ListCache<A> {
	/** The same object as the one given, with the reads cached and the writes dropping the cache. */
	api: A;
	/** Drops every answer (an account switch, a sign-out). */
	clear(): void;
	/**
	 * Runs `read` with the cache bypassed: the cached read it makes asks the server and its answer replaces the cached
	 * one. The read must be made synchronously inside `read` (a service method that returns the port's promise).
	 */
	fresh<T>(read: () => Promise<T>): Promise<T>;
}

interface Entry {
	promise: Promise<unknown>;
	/** When the answer arrived; null while the request is in flight (callers join it). */
	at: number | null;
}

type AnyFunction = (...args: unknown[]) => unknown;

/**
 * Reuse is only for the places that consult a list when they open (an invoice's bank links, the movement picker, the
 * recurring panel, the send dialog). A view that MANAGES a list reads it with `fresh`, because the server changes lists
 * with no write from this tab (a sync run or import finishing, another device editing); its answer replaces the cached
 * one, so the consulting places then reuse it.
 *
 * Wraps an API object so that list reads are reused for a short time. An answer is keyed by method and arguments (the
 * account id first), expires after `ttlMs`, is dropped by the writes that change what it holds and by `clear()`, and is
 * never stored when such a write or a clear happened while it was in flight. Failures are not kept, and callers get their own copy of the data.
 */
export function cacheLists<A extends object>(api: A, options: ListCacheOptions<A>): ListCache<A> {
	const ttl = options.ttlMs ?? LIST_CACHE_TTL_MS;
	const now = options.now ?? Date.now;
	const reads = new Set<string>(options.reads);
	const writes = new Map<string, readonly string[]>(Object.entries(options.writes) as [string, readonly string[]][]);
	let entries = new Map<string, Entry>();
	let bypass = false;

	const clear = () => {
		entries = new Map();
	};

	/** Forgets the answers of the given reads; one still in flight is no longer found, so it is never stored for later. */
	const drop = (names: readonly string[]) => {
		for (const key of [...entries.keys()]) if (names.some((name) => key.startsWith(`${name}:`))) entries.delete(key);
	};

	function read(name: string, method: AnyFunction, args: unknown[]): Promise<unknown> {
		const key = `${name}:${JSON.stringify(args)}`;
		const found = bypass ? undefined : entries.get(key);
		if (found && (found.at === null || now() - found.at < ttl)) return found.promise.then((value) => structuredClone(value));
		const mine = entries;
		const entry: Entry = { at: null, promise: Promise.resolve() };
		entry.promise = Promise.resolve(method.apply(api, args)).then(
			(value) => {
				entry.at = now();
				return value;
			},
			(error) => {
				if (mine.get(key) === entry) mine.delete(key);
				throw error;
			}
		);
		mine.set(key, entry);
		return entry.promise.then((value) => structuredClone(value));
	}

	function write(method: AnyFunction, args: unknown[], dropped: readonly string[]): unknown {
		drop(dropped);
		try {
			return Promise.resolve(method.apply(api, args)).finally(() => drop(dropped));
		} catch (error) {
			drop(dropped);
			throw error;
		}
	}

	const proxy = new Proxy(api, {
		get(target, property, receiver) {
			const value = Reflect.get(target, property, receiver);
			if (typeof property !== 'string' || typeof value !== 'function') return value;
			if (reads.has(property)) return (...args: unknown[]) => read(property, value as AnyFunction, args);
			const dropped = writes.get(property);
			if (dropped) return (...args: unknown[]) => write(value as AnyFunction, args, dropped);
			return value;
		}
	});
	return { api: proxy, clear, fresh(read) {
			bypass = true;
			try {
				return read();
			} finally {
				bypass = false;
			}
		}
	};
}
