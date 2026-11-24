import { afterEach, describe, expect, it, vi } from 'vitest';
import { BrowserFiles } from './files';

interface FakeAnchor {
	href: string;
	download: string;
	target: string;
	rel: string;
	click: () => void;
	remove: () => void;
}

function browser(popupsBlocked: boolean) {
	const clicked: FakeAnchor[] = [];
	const opened: string[] = [];
	vi.stubGlobal('URL', { createObjectURL: () => 'blob:x', revokeObjectURL: () => {} });
	vi.stubGlobal('document', {
		createElement: () => {
			const anchor: FakeAnchor = { href: '', download: '', target: '', rel: '', click: () => clicked.push(anchor), remove: () => {} };
			return anchor;
		},
		body: { append: () => {} }
	});
	// Like the HTML spec: `noopener` always yields null; a blocked popup yields null too.
	vi.stubGlobal('window', {
		open: (url: string, _target: string, features = '') => {
			if (popupsBlocked) return null;
			opened.push(url);
			return features.includes('noopener') ? null : { opener: {} };
		}
	});
	return { clicked, opened };
}

describe('BrowserFiles.openFile', () => {
	afterEach(() => vi.unstubAllGlobals());

	it('opens the file in a new tab without also downloading it', () => {
		const { clicked, opened } = browser(false);
		new BrowserFiles().openFile('a.pdf', new Blob(['x']));
		expect(opened).toEqual(['blob:x']);
		expect(clicked.filter((anchor) => anchor.download)).toEqual([]);
	});

	it('downloads the file once when the popup is blocked', () => {
		const { clicked } = browser(true);
		new BrowserFiles().openFile('a.pdf', new Blob(['x']));
		expect(clicked.filter((anchor) => anchor.download === 'a.pdf')).toHaveLength(1);
	});
});
