/* Deterministic API fixtures (wire shapes, snake_case) served through page.route. */

export const USER = {
	id: 1,
	username: 'admin',
	display_name: 'Administrador con un nombre bastante largo',
	// A regular user with granted administration rights: works on their account and can switch to Administration.
	role: 'user',
	admin_granted: true,
	can_admin: true,
	disabled: false,
	must_change_password: false,
	created_at: '2025-01-01T00:00:00Z',
	email: 'admin@example.com',
	email_verified: true,
	mfa_enabled: false
};

/** The same person without administration rights. */
export const PLAIN_USER = { ...USER, admin_granted: false, can_admin: false };

/** A pure administrator: system only, no business accounts. */
export const PURE_ADMIN = { ...USER, id: 9, username: 'root', display_name: 'Root', role: 'admin', admin_granted: false, can_admin: true };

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
	const nonFiscal = index === 2;
	return {
		id: index + 1,
		direction: received ? 'received' : 'issued',
		// The third invoice is a non-fiscal collection note, numbered in its own NF- sequence.
		invoice_number: nonFiscal ? 'NF-000001' : received ? `00000${index - 3}` : `F-00000${index + 1}`,
		// Payment notes carry the supplier's own number apart from the system one.
		supplier_reference: received ? `SUP-77${index}` : null,
		// Paid notes reconciled with the bank carry the movement's date and reference (the second note only).
		payment: index === 1 ? { date: '2026-11-20', reference: '001234567890' } : null,
		fiscal: !nonFiscal,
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
		linked_invoice_id: index % 3 === 1 && index !== 4 ? 1 : null,
		linked_pocket_id: index === 4 ? 1 : null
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
	{ id: 2, username: 'lector.con.nombre.de.usuario.largo', display_name: 'Lector de Prueba con Apellidos Muy Largos y Compuestos', role: 'user', admin_granted: false, can_admin: false, disabled: false, must_change_password: false, created_at: '2025-02-01T00:00:00Z', email: null, email_verified: false, mfa_enabled: true },
	{ id: 3, username: 'inactivo', display_name: 'Usuario Inactivo', role: 'user', admin_granted: false, can_admin: false, disabled: true, must_change_password: false, created_at: '2025-02-02T00:00:00Z', email: null, email_verified: false, mfa_enabled: false },
	PURE_ADMIN
];

export const GRANTS = [{ reader: { id: 2, username: USERS[1].username, display_name: USERS[1].display_name }, level: 'read', created_at: '2025-03-01T00:00:00Z' }];

export const SYSTEM_MAIL = {
	configured: true,
	host: 'smtp.sistema.example.com',
	port: 587,
	tls: 'starttls',
	username: 'sistema@example.com',
	from_email: 'no-responder@example.com',
	from_name: 'Facturador',
	enabled: true,
	password_set: true,
	updated_at: '2026-02-03T10:20:00Z',
	updated_by: 1
};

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
		fiscal: true,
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

/* Automatic bank sync */

export const BANK_SYNC_SETTINGS = {
	enabled: true,
	frequency: 'daily',
	weekday: null,
	day_of_month: null,
	time: '02:00',
	timezone: 'America/Caracas',
	lookback_days: 5,
	max_retries: 1,
	retry_delay_minutes: 10,
	suspend_after_failures: 4,
	next_run_at: '2099-01-01T06:00:00Z',
	available: true
};

export const BANK_SYNC_CYCLES = [
	{ id: 'cycle-3', trigger: 'scheduled', triggered_by: null, status: 'completed', created_at: '2026-11-27T06:00:00Z', started_at: '2026-11-27T06:00:01Z', finished_at: '2026-11-27T06:03:00Z', runs_total: 2, runs_succeeded: 1, runs_failed: 1 },
	{ id: 'cycle-2', trigger: 'manual', triggered_by: 1, status: 'completed', created_at: '2026-11-26T15:00:00Z', started_at: '2026-11-26T15:00:01Z', finished_at: '2026-11-26T15:01:00Z', runs_total: 1, runs_succeeded: 1, runs_failed: 0 },
	{ id: 'cycle-1', trigger: 'scheduled', triggered_by: null, status: 'completed', created_at: '2026-11-25T06:00:00Z', started_at: '2026-11-25T06:00:01Z', finished_at: '2026-11-25T06:00:30Z', runs_total: 0, runs_succeeded: 0, runs_failed: 0 }
];

export const BANK_SYNC_CYCLE_RUNS = [
	{ id: 'run-1', bank_account_id: 1, owner_id: 1, bank_account_alias: 'Banesco operaciones principales', bank_code: '0134', status: 'succeeded', attempt: 1, period_from: '2026-11-24', period_to: '2026-11-27', rows_total: 8, rows_inserted: 6, rows_duplicated: 2, statement_import_id: 11, failure: null, created_at: '2026-11-27T06:00:02Z', finished_at: '2026-11-27T06:01:00Z' },
	{ id: 'run-2', bank_account_id: 3, owner_id: 2, bank_account_alias: 'Banesco nómina con un alias bastante largo para probar', bank_code: '0134', status: 'failed', attempt: 1, period_from: '2026-11-24', period_to: '2026-11-27', rows_total: 0, rows_inserted: 0, rows_duplicated: 0, statement_import_id: null, failure: { code: 'bank_sync.run.security_question_unknown', params: { detail: 'Nombre de su primera mascota' }, message: 'x' }, created_at: '2026-11-27T06:00:02Z', finished_at: '2026-11-27T06:02:00Z' }
];

export const BANK_SYNC_OFFER = {
	providers: [
		{
			id: 'banesco',
			bank_code: '0134',
			name: 'Banesco',
			fields: [
				{ key: 'username', kind: 'text', required: true, min: null },
				{ key: 'password', kind: 'secret', required: true, min: null },
				{ key: 'securityAnswers', kind: 'question_answer_list', required: true, min: 1 },
				{ key: 'accountSuffix', kind: 'digits', required: true, min: 4 }
			]
		}
	],
	default_account_suffix: '4508'
};

export const BANK_SYNC_CONFIG = {
	bank_account_id: 1,
	provider: 'banesco',
	account_suffix: '4508',
	enabled: true,
	disabled_reason: null,
	disabled_at: null,
	consecutive_failures: 0,
	username: 'ana.perez',
	password_set: true,
	security_questions: [{ question: 'Nombre de su primera mascota', answer_set: true }],
	updated_at: '2026-11-26T10:00:00Z'
};

export const BANK_SYNC_CONFIG_SUMMARY = { bank_account_id: 1, provider: 'banesco', account_suffix: '4508', enabled: true, disabled_reason: null, disabled_at: null, last_run: { id: 'r-9', status: 'succeeded', created_at: '2026-11-27T06:00:02Z', finished_at: '2026-11-27T06:01:00Z', failure: null } };

export const BANK_SYNC_RUNS = {
	items: [
		{ id: 'r-9', cycle_id: 'cycle-3', status: 'succeeded', attempt: 1, max_attempts: 3, period_from: '2026-11-24', period_to: '2026-11-27', rows_total: 8, rows_inserted: 6, rows_duplicated: 2, statement_import_id: 11, created_at: '2026-11-27T06:00:02Z', finished_at: '2026-11-27T06:01:00Z', next_attempt_at: null, failure: null, note: null, attempts: [{ attempt: 1, status: 'succeeded', started_at: '2026-11-27T06:00:03Z', finished_at: '2026-11-27T06:01:00Z', failure: null, note: null }] },
		{ id: 'r-8', cycle_id: 'cycle-2', status: 'retry_scheduled', attempt: 2, max_attempts: 3, period_from: '2026-11-23', period_to: '2026-11-26', rows_total: 0, rows_inserted: 0, rows_duplicated: 0, statement_import_id: null, created_at: '2026-11-26T15:00:02Z', finished_at: null, next_attempt_at: '2026-11-26T18:15:00Z', failure: null, note: { code: 'bank_sync.retry_scheduled', params: { attempt: 2, attempts: 3, retry_at: '14:15' }, message: 'x' }, attempts: [{ attempt: 1, status: 'failed', started_at: '2026-11-26T15:00:03Z', finished_at: '2026-11-26T15:01:00Z', failure: { code: 'bank_sync.run.bank_unavailable', params: { detail: 'HTTP 503' }, message: 'x' }, note: null }] },
		{ id: 'r-7', cycle_id: 'cycle-1', status: 'failed', attempt: 1, max_attempts: 3, period_from: '2026-11-22', period_to: '2026-11-25', rows_total: 0, rows_inserted: 0, rows_duplicated: 0, statement_import_id: null, created_at: '2026-11-25T06:00:02Z', finished_at: '2026-11-25T06:01:00Z', next_attempt_at: null, failure: { code: 'bank_sync.run.login_rejected', params: { detail: 'Clave incorrecta' }, message: 'x' }, note: null, attempts: [{ attempt: 1, status: 'failed', started_at: '2026-11-25T06:00:03Z', finished_at: '2026-11-25T06:01:00Z', failure: { code: 'bank_sync.run.login_rejected', params: { detail: 'Clave incorrecta' }, message: 'x' }, note: null }] }
	],
	total: 3,
	limit: 10,
	offset: 0
};

export const TAX_UNITS = [
	{ id: 2, valid_from: '2025-06-02', value: 43, gazette_ref: 'Gaceta Oficial 43.140, Providencia SNAT/2025/000048', source: 'seed', created_at: '2026-01-01T00:00:00Z' },
	{ id: 1, valid_from: '2023-01-01', value: 9, gazette_ref: null, source: 'seed', created_at: '2026-01-01T00:00:00Z' }
];

/** A pocket with a long name, one with no movements and one in another currency. */
export const POCKETS = [
	{ id: 1, name: 'Vacaciones de fin de año con toda la familia en la playa', description: 'Aporte mensual para pasajes, hospedaje y comidas', currency_code: 'USD', movement_count: 3, balance: 1130, balance_cents: 113000, deposited: 1250, deposited_cents: 125000, withdrawn: 120, withdrawn_cents: 12000, fees: 1.5, fees_cents: 150, created_at: '2026-01-02T10:00:00Z' },
	{ id: 2, name: 'Emergencias', description: '', currency_code: 'VES', movement_count: 0, balance: 0, balance_cents: 0, deposited: 0, deposited_cents: 0, withdrawn: 0, withdrawn_cents: 0, fees: 0, fees_cents: 0, created_at: '2026-01-03T10:00:00Z' }
];

export const POCKET_MOVEMENTS = [
	{ id: 13, pocket_id: 1, kind: 'withdrawal', booked_on: '2026-03-20', description: 'Reserva del hospedaje', amount: -120, amount_cents: -12000, fee: 0, fee_cents: 0, received_cents: 12000, balance_change_cents: -12000, bank_movement: null, attachment_count: 0, created_by: 1, created_at: '2026-03-20T10:00:00Z' },
	{ id: 12, pocket_id: 1, kind: 'deposit', booked_on: '2026-03-05', description: 'Aporte de marzo', amount: 251.5, amount_cents: 25150, fee: 1.5, fee_cents: 150, received_cents: 25000, balance_change_cents: 25000, bank_movement: { id: 5, booked_on: '2026-03-05', reference: 'REF900004', description: 'Transferencia', amount: -250, amount_cents: -25000, account_alias: 'Cuenta en dólares', currency_code: 'USD' }, attachment_count: 1, created_by: 1, created_at: '2026-03-05T10:00:00Z' },
	{ id: 11, pocket_id: 1, kind: 'deposit', booked_on: '2026-01-05', description: '', amount: 1000, amount_cents: 100000, fee: 0, fee_cents: 0, received_cents: 100000, balance_change_cents: 100000, bank_movement: null, attachment_count: 0, created_by: 1, created_at: '2026-01-05T10:00:00Z' }
];

export const POCKET_ATTACHMENT = { id: 31, movement_id: 12, file_name: 'comprobante-de-la-transferencia-de-marzo.pdf', content_type: 'application/pdf', size_bytes: 20480, created_at: '2026-03-05T10:00:00Z' };
