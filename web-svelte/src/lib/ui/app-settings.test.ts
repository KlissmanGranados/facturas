import { describe, expect, it, vi } from 'vitest';
import { AppStore } from './app.svelte';

vi.mock('$app/navigation', () => ({ goto: vi.fn(async () => {}) }));

function store() {
	vi.stubGlobal('localStorage', { getItem: () => null, setItem: () => {}, removeItem: () => {} });
	vi.stubGlobal('location', { pathname: '/' });
	return new AppStore({ setToken: vi.fn(), setLocale: vi.fn() } as never);
}

describe('unsaved settings', () => {
	it('is false while the draft equals the saved settings', () => {
		expect(store().settingsDirty).toBe(false);
	});

	it('is true while the draft differs and false again once it matches (saved or discarded)', () => {
		const s = store();
		s.settingsDraft.issuerName = 'Acme';
		expect(s.settingsDirty).toBe(true);
		s.settings = JSON.parse(JSON.stringify(s.settingsDraft));
		expect(s.settingsDirty).toBe(false);
		s.settingsDraft.issuerName = 'Other';
		expect(s.settingsDirty).toBe(true);
		s.settingsDraft = JSON.parse(JSON.stringify(s.settings));
		expect(s.settingsDirty).toBe(false);
	});
});
