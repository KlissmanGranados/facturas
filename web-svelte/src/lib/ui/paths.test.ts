import { describe, expect, it } from 'vitest';
import { editorIdFrom, editorPath } from './paths';

describe('editor address', () => {
	it('puts a stored note id in the query and keeps the direction for new notes', () => {
		expect(editorPath('issued')).toBe('/editor');
		expect(editorPath('received')).toBe('/editor?direction=received');
		expect(editorPath('received', 7)).toBe('/editor?id=7');
		expect(editorPath('issued', null)).toBe('/editor');
	});

	it('reads only a positive integer id', () => {
		const from = (query: string) => editorIdFrom(new URLSearchParams(query));
		expect(from('id=12')).toBe(12);
		for (const bad of ['', 'id=', 'id=abc', 'id=-3', 'id=0', 'id=1.5', 'id=9999999999999999999']) expect(from(bad)).toBeNull();
	});
});
