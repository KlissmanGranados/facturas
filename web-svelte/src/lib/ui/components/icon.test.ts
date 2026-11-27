import { describe, expect, it } from 'vitest';
import { render } from 'svelte/server';
import Icon from './Icon.svelte';
import { iconPaths } from './icon-paths';

describe('Icon', () => {
	it('renders a decorative currentColor svg by default', () => {
		const { body } = render(Icon, { props: { name: 'add' } });
		expect(body).toContain('<svg');
		expect(body).toContain('stroke="currentColor"');
		expect(body).toContain('aria-hidden="true"');
		expect(body).toContain('viewBox="0 0 24 24"');
	});

	it('exposes an accessible name when a label is given', () => {
		const { body } = render(Icon, { props: { name: 'add', label: 'Add' } });
		expect(body).toContain('aria-label="Add"');
		expect(body).not.toContain('aria-hidden');
	});

	it('has path data for every icon', () => {
		for (const body of Object.values(iconPaths)) expect(body).toMatch(/<(path|circle|rect)/);
	});
});
