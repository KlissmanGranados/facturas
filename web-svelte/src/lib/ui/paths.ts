import type { InvoiceDirection } from '#lib/domain';

/** Routes of the app (SvelteKit file routes under src/routes). */
export const paths = {
	login: '/login',
	/** First-run creation of the administrator. */
	setup: '/setup',
	home: '/',
	/** Cobrar: issued invoices. */
	invoices: '/invoices',
	/** Pagar: received invoices. */
	payables: '/payables',
	editor: '/editor',
	exports: '/exports',
	clients: '/clients',
	taxes: '/taxes',
	withholdings: '/withholdings',
	sharing: '/sharing',
	taxUnits: '/tax-units',
	users: '/users',
	systemMail: '/system-mail',
	banks: '/banks',
	pockets: '/pockets',
	backups: '/backups',
	bankSync: '/bank-sync',
	settings: '/settings'
} as const;

/** The history list of the direction. */
export function listPath(direction: InvoiceDirection): string {
	return direction === 'received' ? paths.payables : paths.invoices;
}

/**
 * The editor route. A stored note travels as `?id=` (its direction comes with it); the direction of a
 * new invoice travels in the query (issued is the default).
 */
export function editorPath(direction: InvoiceDirection, id?: number | null): string {
	if (id != null) return `${paths.editor}?id=${id}`;
	return direction === 'received' ? `${paths.editor}?direction=received` : paths.editor;
}

/** The detail of a pocket, which travels as `?id=`. */
export function pocketPath(id: number): string {
	return `${paths.pockets}?id=${id}`;
}

/** The `id` of a query string, or null when absent or not a positive integer. */
function idFrom(search: { get(name: string): string | null }): number | null {
	const raw = search.get('id');
	if (raw === null || !/^\d+$/.test(raw)) return null;
	const id = Number(raw);
	return Number.isSafeInteger(id) && id > 0 ? id : null;
}

/** The note id named by the editor's query string. */
export const editorIdFrom = idFrom;
/** The pocket id named by the pockets page's query string. */
export const pocketIdFrom = idFrom;
