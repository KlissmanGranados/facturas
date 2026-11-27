/* Deterministic API fixtures (wire shapes, snake_case) served through page.route. */

export const USER = {
	id: 1,
	username: 'admin',
	display_name: 'Administrador con un nombre bastante largo',
	role: 'admin',
	created_at: '2025-01-01T00:00:00Z',
	email: 'admin@example.com',
	email_verified: true,
	mfa_enabled: false
};

export const ACCOUNTS = [{ owner: { id: 1, username: 'admin', display_name: USER.display_name }, permission: 'owner' }];

export const SETTINGS = {
	currency_code: 'VES',
	currency_symbol: 'Bs.',
	theme: 'dark',
	locale: 'es',
	issuer_name: 'Inversiones y Servicios Tecnológicos Internacionales del Caribe, C.A.',
	issuer_document: 'J-12345678-9',
	issuer_address: 'Avenida Principal de Las Mercedes, Edificio Torre Empresarial, Piso 12, Oficina 12-B, Caracas',
	issuer_phone: '+58 212 555 0100',
	issuer_email: 'facturacion@empresa-con-dominio-muy-largo.example.com'
};

const LONG_NAMES = [
	'Corporación Internacional de Distribución y Comercialización de Productos Alimenticios y Bebidas, C.A.',
	'Asociación Civil para el Desarrollo Sostenible de las Comunidades Rurales del Occidente del País',
	'Servicios Profesionales de Ingeniería, Arquitectura y Construcción Integral Sociedad Anónima',
	'Ana María de los Ángeles Fernández-Rodríguez de la Santísima Trinidad',
	'Tecnología',
	'Importadora Los Andes',
	'Farmacia Central 24 Horas',
	'Grupo Empresarial Orinoco Holdings International Limited'
];

export const CLIENTS = LONG_NAMES.map((name, index) => ({
	id: index + 1,
	name,
	document_type: index % 2 ? 'V' : 'J',
	document_number: `${12000000 + index}-${index}`,
	email: `contacto${index}@cliente-con-un-dominio-bastante-largo-${index}.example.com`,
	phone: `+58 41${index} 555 01${index}0`,
	address: 'Calle 5 con Avenida 3, Sector Industrial La Yaguara, Galpón 7, Caracas, Distrito Capital',
	city: 'Caracas',
	// Only the second client can be emailed (the first one keeps its "no billing email" cases).
	...(index === 1 ? { billing_email: 'facturacion@cliente-dos.example.com' } : {})
}));

export const TAXES = [
	{ id: 1, name: 'IVA General', rate: 16, is_default: true, active: true },
	{ id: 2, name: 'IVA Reducido', rate: 8, is_default: false, active: true },
	{ id: 3, name: 'IGTF (Impuesto a las Grandes Transacciones Financieras)', rate: 3, is_default: false, active: false }
];

export const WITHHOLDINGS = [
	{ id: 1, name: 'Retención ISLR servicios', rate: 5, base: 'subtotal', subtrahend: null, is_default: true, active: true },
	{ id: 2, name: 'Retención IVA 75%', rate: 75, base: 'taxes', subtrahend: 1500, subtrahend_currency_code: 'VES', subtrahend_currency_symbol: 'Bs.', is_default: false, active: true }
];

export const INVOICES = Array.from({ length: 8 }, (_, index) => {
	const received = index >= 4;
	return {
		id: index + 1,
		direction: received ? 'received' : 'issued',
		invoice_number: `${received ? 'R' : 'F'}-00000${index + 1}`,
		date: `2026-0${(index % 9) + 1}-1${index}`,
		client_id: index + 1,
		notes: 'Pago a 30 días. Favor depositar en la cuenta indicada y enviar el comprobante por correo electrónico.',
		currency_code: 'VES',
		currency_symbol: 'Bs.',
		exchange_rate: 1,
		rate_currency_code: 'VES',
		rate_currency_symbol: 'Bs.',
		items: [
			{ id: index * 10 + 1, description: 'Servicio de consultoría especializada en implementación de sistemas de gestión', quantity: 2, unit_price: 1250.5 },
			{ id: index * 10 + 2, description: 'Licencia anual', quantity: 1, unit_price: 9999.99 }
		],
		taxes: [{ id: index * 10 + 1, tax_id: 1, name: 'IVA General', rate: 16 }],
		withholdings: [{ id: index * 10 + 1, withholding_id: 1, name: 'Retención ISLR servicios', rate: 5, base: 'subtotal', amount: 100 }],
		status: ['PENDIENTE', 'PAGADA', 'ANULADA', 'PENDIENTE'][index % 4],
		// The second invoice comes from a template that sends from the second sender.
		email_sender_id: index === 1 ? 2 : null,
		// ... and from a recurring template with the second mail template (when the account has any).
		email_template_id: index === 1 ? 2 : null
	};
});

export const ATTACHMENT = { id: 1, invoice_id: 1, file_name: 'comprobante.pdf', content_type: 'application/pdf', size_bytes: 2048, created_at: '2026-01-01T00:00:00Z', send_by_email: false };

export const BANK_ACCOUNTS = [
	{ id: 1, bank_code: '0134', bank_name: 'Banesco', alias: 'Banesco operaciones principales', account_mask: '0195101951024508', currency_code: 'VES', movement_count: 6 },
	{ id: 2, bank_code: '0105', bank_name: 'Mercantil', alias: 'Mercantil USD', account_mask: '0105****5678', currency_code: 'USD', movement_count: 0 }
];

export const MOVEMENTS = Array.from({ length: 12 }, (_, index) => {
	const credit = index % 3 !== 0;
	const cents = (credit ? 1 : -1) * (150000 + index * 12345);
	return {
		id: index + 1,
		bank_account_id: (index % 2) + 1,
		import_id: 1,
		booked_on: `2026-03-${String(index + 1).padStart(2, '0')}`,
		reference: `REF${900000 + index}`,
		description: `Transferencia recibida del cliente número ${index + 1} por concepto de pago de factura pendiente`,
		amount: cents / 100,
		amount_cents: cents,
		direction: credit ? 'credit' : 'debit',
		reconciliation_status: ['UNMATCHED', 'MATCHED', 'UNMATCHED'][index % 3],
		linked_invoice_id: index % 3 === 1 ? 1 : null
	};
});

export const STATEMENTS = [
	{
		id: 1,
		bank_account_id: 1,
		format: 'banesco_csv',
		file_name: 'estado-de-cuenta-banesco-marzo-2026-version-final-definitiva.csv',
		status: 'COMPLETED',
		period_from: '2026-03-01',
		period_to: '2026-03-31',
		rows_total: 12,
		rows_inserted: 12,
		rows_duplicated: 0,
		error_code: null,
		error_line: null,
		uploaded_at: '2026-04-01T10:00:00Z'
	}
];

export const EXPORTS = [
	{ id: 1, direction: 'issued', status: 'finished', file_name: 'facturas-emitidas-2026-03-con-nombre-largo.zip', invoice_count: 4, size_bytes: 123456, created_at: '2026-04-01T10:00:00Z', finished_at: '2026-04-01T10:01:00Z', expires_at: '2099-04-03T10:01:00Z', error_code: null },
	{ id: 2, direction: 'received', status: 'expired', file_name: 'facturas-recibidas.zip', invoice_count: 2, size_bytes: 2048, created_at: '2026-01-01T10:00:00Z', finished_at: '2026-01-01T10:01:00Z', expires_at: '2026-01-03T10:01:00Z', error_code: null }
];

export const BACKUPS = [
	{ id: 1, kind: 'scheduled', status: 'succeeded', file_name: 'respaldo-2026-04-01-0300.zip', size_bytes: 5242880, sha256: 'a'.repeat(64), error: null, created_by: null, created_at: '2026-04-01T03:00:00Z', started_at: '2026-04-01T03:00:00Z', finished_at: '2026-04-01T03:01:00Z' },
	{ id: 2, kind: 'manual', status: 'failed', file_name: null, size_bytes: null, sha256: null, error: 'disk full', created_by: 1, created_at: '2026-04-02T03:00:00Z', started_at: null, finished_at: null }
];

export const BACKUP_SETTINGS = { enabled: true, frequency: 'weekly', weekday: 'monday', day_of_month: null, time: '03:00', timezone: 'America/Caracas', retention: 7, next_run_at: '2099-01-01T03:00:00Z' };

export const USERS = [
	USER,
	{ id: 2, username: 'lector.con.nombre.de.usuario.largo', display_name: 'Lector de Prueba con Apellidos Muy Largos y Compuestos', role: 'user', created_at: '2025-02-01T00:00:00Z', email: null, email_verified: false, mfa_enabled: true }
];

export const GRANTS = [{ reader: { id: 2, username: USERS[1].username, display_name: USERS[1].display_name }, created_at: '2025-03-01T00:00:00Z' }];

/** A monthly template (day 31) of the first client, which has no billing email. */
export const RECURRING = [
	{
		id: 1,
		client_id: 1,
		name: 'Mensualidad de soporte con un nombre bastante largo para probar el ajuste',
		notes: '',
		currency_code: 'VES',
		currency_symbol: 'Bs',
		rate_currency_code: 'USD',
		rate_currency_symbol: '$',
		items: [{ description: 'Soporte', quantity: 1, unit_price: 100 }],
		taxes: [],
		withholdings: [],
		frequency: 'monthly',
		weekday: null,
		day_of_month: 31,
		time: '09:00',
		timezone: 'America/Caracas',
		start_date: '2026-12-01',
		end_date: null,
		active: true,
		auto_send: false,
		cc: ['contabilidad@cliente.example.com'],
		bcc: [],
		amounts_in: 'base',
		next_run_at: '2026-12-31T13:00:00Z',
		last_run_at: null,
		created_at: '2026-11-01T00:00:00Z',
		updated_at: '2026-11-01T00:00:00Z'
	}
];

export const RECURRING_RUNS = [
	{ id: 1, period_key: '2026-11', scheduled_for: '2026-11-30T13:00:00Z', status: 'failed', invoice_id: null, error: 'recurring.rate_unavailable', email_status: null, rate: null, created_at: '2026-11-30T13:00:01Z' },
	{ id: 2, period_key: '2026-10', scheduled_for: '2026-10-31T13:00:00Z', status: 'created', invoice_id: 1, error: null, email_status: null, rate: 40, created_at: '2026-10-31T13:00:01Z' }
];

const SENDER_BASE = { port: 587, tls: 'starttls', password_set: true, auth_method: 'password', oauth_email: null, oauth_status: null };
export const MAIL_SENDERS = {
	senders: [
		{ ...SENDER_BASE, id: 1, name: 'Principal', is_default: true, host: 'smtp.gmail.com', username: 'principal@gmail.com', from_email: 'principal@gmail.com', from_name: 'Empresa', enabled: true },
		{
			...SENDER_BASE,
			id: 2,
			name: 'Ventas con un nombre bastante largo para probar el ajuste',
			is_default: false,
			host: 'smtp-mail.outlook.com',
			username: '',
			from_email: 'ventas@outlook.com',
			from_name: 'Ventas',
			enabled: false,
			password_set: false,
			auth_method: 'microsoft',
			oauth_email: 'ventas.con.un.correo.muy.largo@outlook.com',
			oauth_status: 'reconnect_required'
		}
	],
	microsoft_available: true
};
/** What the server answers when an Outlook personal sender is created: not connected yet. */
export const NEW_MS_SENDER = { ...SENDER_BASE, id: 9, name: 'Personal', is_default: false, host: 'smtp-mail.outlook.com', username: '', from_email: '', from_name: '', enabled: false, password_set: false, auth_method: 'microsoft' };
export const MS_CONNECT = { session_id: 'e2e-session', user_code: 'ABCD1234', verification_uri: 'https://microsoft.com/devicelogin', expires_at: '2099-01-01T00:15:00Z', interval: 5 };

/** Accounts start without mail templates (so existing flows send the generic text); specs install TEMPLATES. */
export const NO_TEMPLATES = { templates: [] };
export const TEMPLATES = {
	templates: [
		{ id: 1, name: 'Mensual', subject: '{{client_name}} Factura {{invoice_number}} : {{invoice_date}}', body: 'Hola, aquí le estoy dejando la factura de {{invoice_month}}', is_default: true },
		{ id: 2, name: 'Recordatorio con un nombre bastante largo para probar el ajuste', subject: 'Recordatorio {{invoice_number}}', body: 'Total: {{ invoice_total }}', is_default: false }
	]
};
export const TEMPLATE_VARIABLES = {
	variables: [
		{ name: 'client_name', description: 'Nombre del cliente', example: 'Cliente Ejemplo C.A.' },
		{ name: 'client_document', description: 'Documento del cliente (tipo y número)', example: 'J-12345678-9' },
		{ name: 'invoice_number', description: 'Número de la factura', example: 'F-000123' },
		{ name: 'invoice_date', description: 'Fecha de la factura (dd/mm/aaaa)', example: '26/11/2026' },
		{ name: 'invoice_month', description: 'Mes y año de la factura', example: 'noviembre 2026' },
		{ name: 'invoice_year', description: 'Año de la factura', example: '2026' },
		{ name: 'invoice_total', description: 'Total a cobrar con su moneda', example: 'Bs. 1.234,56' },
		{ name: 'invoice_currency', description: 'Código de la moneda', example: 'VES' },
		{ name: 'issuer_name', description: 'Nombre del emisor', example: 'Mi Empresa' },
		{ name: 'sender_name', description: 'Nombre del remitente', example: 'Empresa' }
	]
};
