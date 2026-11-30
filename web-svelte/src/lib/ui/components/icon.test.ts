import { describe, expect, it } from 'vitest';
import { render } from 'svelte/server';
import Icon from './Icon.svelte';
import InvoiceStatusBadge, { INVOICE_STATUS_ICON } from './InvoiceStatusBadge.svelte';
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

describe('InvoiceStatusBadge', () => {
	it('pairs every status with an existing icon so meaning does not rely on color', () => {
		expect(INVOICE_STATUS_ICON).toEqual({ PAGADA: 'ok', PENDIENTE: 'clock', ANULADA: 'void' });
		for (const name of Object.values(INVOICE_STATUS_ICON)) expect(iconPaths).toHaveProperty(name);
	});

	it('renders the icon next to the text', () => {
		for (const status of ['PAGADA', 'PENDIENTE', 'ANULADA'] as const) {
			const { body } = render(InvoiceStatusBadge, { props: { status } });
			expect(body).toContain('<svg');
			expect(body).toContain('aria-hidden="true"');
		}
	});
});
