import type { AsyncRelease, KeyedLock, Release, SlotPool } from '../../application/ports.ts';

/** For tests and the CLI; replicas share locks through the Redis adapter. */
export class InMemoryKeyedLock implements KeyedLock {
	readonly #held = new Set<string>();

	async tryAcquire(key: string): Promise<AsyncRelease | undefined> {
		if (this.#held.has(key)) {
			return undefined;
		}
		this.#held.add(key);
		let released = false;
		return async () => {
			if (!released) {
				released = true;
				this.#held.delete(key);
			}
		};
	}
}

/** Browser slots of this process only. */
export class InMemorySlotPool implements SlotPool {
	readonly #size: number;
	#used = 0;

	constructor(size: number) {
		if (!Number.isInteger(size) || size < 1) {
			throw new Error('Slot pool size must be a positive integer');
		}
		this.#size = size;
	}

	tryAcquire(): Release | undefined {
		if (this.#used >= this.#size) {
			return undefined;
		}
		this.#used++;
		let released = false;
		return () => {
			if (!released) {
				released = true;
				this.#used--;
			}
		};
	}
}
