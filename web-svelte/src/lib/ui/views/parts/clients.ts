import type { Client } from '#lib/domain';
import { icons } from '../../icons';

/** Clients of the document type (any when empty) matching the search text. */
export function filterClients(clients: Client[], query: string, documentType: string): Client[] {
	const needle = query.trim().toLowerCase();
	return clients
		.filter((client) => documentType === '' || client.documentType === documentType)
		.filter(
			(client) =>
				needle === '' ||
				[client.name, client.documentNumber, client.email, client.city, client.phone].some((field) =>
					field.toLowerCase().includes(needle)
				)
		);
}

/** The visible page (clamped to the last one) and its slice bounds. */
export function pageRange(total: number, page: number, pageSize: number): { page: number; start: number; end: number } {
	const last = Math.floor(Math.max(total - 1, 0) / pageSize);
	const current = Math.min(Math.max(page, 0), last);
	const start = Math.min(current * pageSize, total);
	return { page: current, start, end: Math.min(start + pageSize, total) };
}

export function dash(value: string): string {
	return value.trim() === '' ? icons.emptyCell : value;
}
