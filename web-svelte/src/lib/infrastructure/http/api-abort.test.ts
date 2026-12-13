import { describe, expect, it } from 'vitest';
import { emptyFilter, emptyMovementFilter, type InvoicePageRequest } from '#lib/domain';
import { AppError } from '#lib/application/errors';
import { HttpApi } from './api';

/** A fetch that never answers on its own: it rejects the way the browser does once its signal aborts. */
function hangingFetch() {
	const seen: AbortSignal[] = [];
	const fetcher = ((_input: RequestInfo | URL, init?: RequestInit) =>
		new Promise<Response>((_resolve, reject) => {
			const signal = init!.signal as AbortSignal;
			seen.push(signal);
			const abort = () => reject(signal.reason instanceof Error ? signal.reason : new DOMException('aborted', 'AbortError'));
			if (signal.aborted) abort();
			else signal.addEventListener('abort', abort);
		})) as typeof fetch;
	return { seen, api: new HttpApi('http://h:8080', fetcher) };
}

const pageRequest: InvoicePageRequest = { direction: 'issued', filter: emptyFilter(), page: 1, pageSize: 25, sort: 'date_desc' };

describe('HttpApi cancellation', () => {
	it('surfaces an aborted request as a cancellation, not as a network error', async () => {
		const { api, seen } = hangingFetch();
		const controller = new AbortController();
		const pending = api.listInvoicePage(1, pageRequest, controller.signal);
		controller.abort();
		const error = await pending.catch((failure: unknown) => failure);
		expect(error).toBeInstanceOf(AppError);
		expect((error as AppError).isCancelled).toBe(true);
		expect((error as AppError).detail.kind).not.toBe('transport');
		// The caller's signal is combined with the timeout one, not replaced by it.
		expect(seen[0]).not.toBe(controller.signal);
	});

	it('a request that was not aborted still fails as a network error', async () => {
		const api = new HttpApi('http://h:8080', (async () => {
			throw new TypeError('Failed to fetch');
		}) as typeof fetch);
		const error = await api.listInvoicePage(1, pageRequest, new AbortController().signal).catch((failure: unknown) => failure);
		expect((error as AppError).detail.kind).toBe('transport');
	});

	it('an already aborted signal never reaches the network as a live request', async () => {
		const { api, seen } = hangingFetch();
		const controller = new AbortController();
		controller.abort();
		const error = await api.listInvoicePage(1, pageRequest, controller.signal).catch((failure: unknown) => failure);
		expect((error as AppError).isCancelled).toBe(true);
		expect(seen[0].aborted).toBe(true);
	});

	it('aborts a bank movements request and surfaces it as a cancellation', async () => {
		const { api, seen } = hangingFetch();
		const controller = new AbortController();
		const pending = api.listBankMovements(1, emptyMovementFilter(), controller.signal);
		controller.abort();
		const error = await pending.catch((failure: unknown) => failure);
		expect((error as AppError).isCancelled).toBe(true);
		expect(seen[0].aborted).toBe(true);
	});
});
