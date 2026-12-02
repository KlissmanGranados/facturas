import { describe, expect, it } from 'vitest';
import { isShared, isWritable, parseGrantLevel, parsePermission, type AccountAccess } from './account';

const access = (permission: AccountAccess['permission']): AccountAccess => ({ owner: { id: 2, username: 'o', displayName: 'O' }, permission });

describe('permissions', () => {
	it('lets the owner and a full grantee write, and a reader only browse', () => {
		expect(isWritable(access('owner'))).toBe(true);
		expect(isWritable(access('full'))).toBe(true);
		expect(isWritable(access('read'))).toBe(false);
	});

	it('marks read and full as shared, not the own account', () => {
		expect(isShared(access('owner'))).toBe(false);
		expect(isShared(access('full'))).toBe(true);
		expect(isShared(access('read'))).toBe(true);
	});

	it('parses unknown permissions and levels as read', () => {
		expect(parsePermission('full')).toBe('full');
		expect(parsePermission('owner')).toBe('owner');
		expect(parsePermission('???')).toBe('read');
		expect(parseGrantLevel('full')).toBe('full');
		expect(parseGrantLevel('')).toBe('read');
	});
});
