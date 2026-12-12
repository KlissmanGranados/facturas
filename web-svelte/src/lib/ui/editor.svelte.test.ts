import { afterEach, describe, expect, it, vi } from 'vitest';
import { defaultSettings, newInvoiceItem, type Attachment, type Invoice } from '#lib/domain';
import { draftInvoice } from './views/invoice/rules';
import { EditorState } from './editor.svelte';

function saved(): Invoice {
	const invoice = draftInvoice('issued', defaultSettings(), [], '');
	return { ...invoice, id: 7, invoiceNumber: '0007', notes: 'n', items: [{ ...newInvoiceItem(), description: 'A', quantity: 1, unitPrice: 10 }] };
}

afterEach(() => vi.restoreAllMocks());

describe('EditorState.isDirty', () => {
	it('is false for a freshly opened invoice', () => {
		expect(new EditorState(saved()).isDirty).toBe(false);
	});

	it.each([
		['a header field', (editor: EditorState) => (editor.invoice.notes = 'changed')],
		['the client', (editor: EditorState) => (editor.invoice.clientId = 99)],
		['the currency', (editor: EditorState) => (editor.invoice.currencyCode = 'EUR')],
		['an item field', (editor: EditorState) => (editor.items[0].description = 'B')],
		['an item quantity', (editor: EditorState) => (editor.items[0].quantity = 5)],
		['an added item', (editor: EditorState) => editor.items.push(newInvoiceItem())],
		['a removed item', (editor: EditorState) => editor.items.splice(0, 1)],
		['a pending file', (editor: EditorState) => editor.pendingFiles.push(new File(['x'], 'a.pdf'))],
		['a removed attachment', (editor: EditorState) => editor.removedAttachments.push({ id: 1 } as Attachment)]
	])('reports %s', (_name, change) => {
		const editor = new EditorState(saved());
		change(editor);
		expect(editor.isDirty).toBe(true);
	});

	it('is clean again once a change is reverted', () => {
		const editor = new EditorState(saved());
		editor.invoice.notes = 'changed';
		expect(editor.isDirty).toBe(true);
		editor.invoice.notes = 'n';
		expect(editor.isDirty).toBe(false);
	});

	it('drives the status of a saved invoice', () => {
		const editor = new EditorState(saved());
		expect(editor.status).toBe('issued');
		editor.invoice.notes = 'changed';
		expect(editor.status).toBe('unsaved');
	});

	it('keeps an unsaved edit unsaved when a status changed elsewhere is synced in', () => {
		const editor = new EditorState(saved());
		editor.syncStatus(7, 'PAGADA');
		expect(editor.isDirty).toBe(false);
		editor.invoice.notes = 'changed';
		editor.syncStatus(7, 'ANULADA');
		expect(editor.isDirty).toBe(true);
		editor.invoice.notes = 'n';
		expect(editor.isDirty).toBe(false);
	});

	// Vitest runs the Svelte server runtime here (no DOM environment is installed), where a `$derived` is recomputed on
	// every read; in the browser it is cached until a dependency changes. The test runs only where deriveds are cached.
	const cachesDeriveds = (() => {
		let runs = 0;
		class Probe {
			value = $state(0);
			doubled = $derived((runs++, this.value * 2));
		}
		const probe = new Probe();
		void probe.doubled;
		void probe.doubled;
		return runs === 1;
	})();

	it.skipIf(!cachesDeriveds)('serialises the invoice once per change, however many times it is read', () => {
		const editor = new EditorState(saved());
		const stringify = vi.spyOn(JSON, 'stringify');
		for (let read = 0; read < 10; read++) void editor.isDirty;
		expect(stringify).toHaveBeenCalledTimes(1);
		editor.invoice.notes = 'changed';
		for (let read = 0; read < 10; read++) void editor.isDirty;
		expect(stringify).toHaveBeenCalledTimes(2);
	});
});
