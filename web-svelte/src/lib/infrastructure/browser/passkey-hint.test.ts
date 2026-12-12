import { describe, expect, it } from 'vitest';
import { PasskeyHintStore } from './passkey-hint';

function memory(): Storage {
	const data = new Map<string, string>();
	return {
		getItem: (key: string) => data.get(key) ?? null,
		setItem: (key: string, value: string) => void data.set(key, value),
		removeItem: (key: string) => void data.delete(key)
	} as unknown as Storage;
}

const throwing = (): Storage =>
	({
		getItem: () => {
			throw new Error('denied');
		},
		setItem: () => {
			throw new Error('denied');
		},
		removeItem: () => {
			throw new Error('denied');
		}
	}) as unknown as Storage;

describe('PasskeyHintStore', () => {
	it('stores, reads and clears the hint', () => {
		const store = new PasskeyHintStore(memory());
		expect(store.get()).toBeNull();
		store.set('ana');
		expect(store.get()).toEqual({ username: 'ana' });
		store.set('luis');
		expect(store.get()).toEqual({ username: 'luis' });
		store.clear();
		expect(store.get()).toBeNull();
	});

	it('ignores a corrupt hint', () => {
		const storage = memory();
		storage.setItem('facturador.passkey_hint', '{oops');
		expect(new PasskeyHintStore(storage).get()).toBeNull();
		storage.setItem('facturador.passkey_hint', JSON.stringify({ username: 3 }));
		expect(new PasskeyHintStore(storage).get()).toBeNull();
	});

	it('remembers the dismissed offer per username', () => {
		const store = new PasskeyHintStore(memory());
		expect(store.offerDismissed('ana')).toBe(false);
		store.dismissOffer('ana');
		store.dismissOffer('ana');
		expect(store.offerDismissed('ana')).toBe(true);
		expect(store.offerDismissed('luis')).toBe(false);
	});

	it('never throws when storage is missing or throws', () => {
		for (const storage of [null, throwing()]) {
			const store = new PasskeyHintStore(storage);
			expect(() => {
				store.set('ana');
				store.clear();
				store.dismissOffer('ana');
			}).not.toThrow();
			expect(store.get()).toBeNull();
			expect(store.offerDismissed('ana')).toBe(false);
		}
	});

	it('remembers the refusal in the tab storage only, and clears it', () => {
		const local = memory();
		const tab = memory();
		const store = new PasskeyHintStore(local, tab);
		expect(store.refused()).toBe(false);
		store.refuse();
		expect(store.refused()).toBe(true);
		expect(new PasskeyHintStore(local, tab).refused()).toBe(true);
		expect(new PasskeyHintStore(local, memory()).refused()).toBe(false);
		store.clearRefusal();
		expect(store.refused()).toBe(false);
	});

	it('survives missing or throwing tab storage', () => {
		for (const tab of [null, throwing()]) {
			const store = new PasskeyHintStore(memory(), tab);
			expect(() => store.refuse()).not.toThrow();
			expect(store.refused()).toBe(false);
			expect(() => store.clearRefusal()).not.toThrow();
		}
	});

	it('forgets the hint only when it names the given user', () => {
		const store = new PasskeyHintStore(memory());
		store.set('ana');
		store.clearFor('luis');
		expect(store.get()).toEqual({ username: 'ana' });
		store.clearFor('ana');
		expect(store.get()).toBeNull();
	});
});
