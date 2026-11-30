import type { InvoiceDirection } from '#lib/domain';

/** Routes of the app (SvelteKit file routes under src/routes). */
export const paths = {
	login: '/login',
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
	banks: '/banks',
	backups: '/backups',
	bankSync: '/bank-sync',
	settings: '/settings'
} as const;

/** The history list of the direction. */
export function listPath(direction: InvoiceDirection): string {
	return direction === 'received' ? paths.payables : paths.invoices;
}

/** The editor route; the direction of a new invoice travels in the query (issued is the default). */
export function editorPath(direction: InvoiceDirection): string {
	return direction === 'received' ? `${paths.editor}?direction=received` : paths.editor;
}
