/** Routes of the app (SvelteKit file routes under src/routes). */
export const paths = {
	login: '/login',
	home: '/',
	invoices: '/invoices',
	editor: '/editor',
	exports: '/exports',
	clients: '/clients',
	taxes: '/taxes',
	sharing: '/sharing',
	users: '/users',
	settings: '/settings'
} as const;
