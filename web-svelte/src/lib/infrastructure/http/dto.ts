import {
	parseRateSource,
	parseAmountsIn,
	convertedUnitPrice,
	parseAmountsVersion,
	CURRENT_AMOUNTS_VERSION,
	parseBackupFrequency,
	parseBackupKind,
	parseBackupStatus,
	parseExportKind,
	parseExportStatus,
	parseWeekday,
	parseInvoiceDirection,
	parseEmailMode,
	parseInvoiceStatus,
	parseLocaleOrDefault,
	parsePermission,
	parseGrantLevel,
	parseRole,
	parseSmtpTls,
	parseTheme,
	type AccountAccess,
	type DirectionSummary,
	type DisplayTotals,
	type InvoicePage,
	type InvoiceSummary,
	type AppSettings,
	type Attachment,
	type Client,
	type Backup,
	type BackupSettings,
	type Export,
	type RateSuggestion,
	RATE_UNAVAILABLE,
	type Grant,
	type MicrosoftConnectSession,
	type MicrosoftPollResult,
	type MicrosoftPollStatus,
	type SmtpSettings,
	type SystemMail,
	type MailSender,
	type MailSenderDraft,
	type MailSenderList,
	type MailTemplate,
	type MailTemplateDraft,
	type MailTemplatePreview,
	type MailTemplateVariable,
	type Invoice,
	type InvoiceItem,
	type InvoiceTax,
	type InvoiceWithholding,
	type NewUser,
	type Tax,
	type Withholding,
	parseWithholdingBase,
	inferSubtrahendKind,
	type Passkey,
	type User,
	type UserSummary
} from '#lib/domain';

/* Wire shapes of the backend REST contract (snake_case JSON). */

export interface ErrorEnvelope {
	error?: { code?: string; message?: string; params?: Record<string, unknown> };
}

export interface UserSummaryDto {
	id: number;
	username: string;
	display_name?: string;
}

export interface UserDto extends UserSummaryDto {
	role?: string;
	admin_granted?: boolean;
	can_admin?: boolean;
	disabled?: boolean;
	must_change_password?: boolean;
	created_at?: string;
	email?: string | null;
	email_verified?: boolean;
	mfa_enabled?: boolean;
	has_passkeys?: boolean;
}

export interface PasskeyDto {
	id: string;
	name: string;
	created_at: string;
	last_used_at?: string | null;
}

export interface PasskeyChallengeDto {
	challenge_id: string;
	options: { publicKey: Record<string, unknown> };
}

export const toPasskey = (dto: PasskeyDto): Passkey => ({
	id: dto.id,
	name: dto.name,
	createdAt: dto.created_at,
	lastUsedAt: dto.last_used_at ?? null
});

export interface MfaEmailResponse {
	email_hint?: string;
	expires_at?: string;
}

export interface MfaSetupResponse {
	secret: string;
	otpauth_url: string;
	qr_png_base64: string;
}

/** The body also carries `refresh_token`, deliberately not modelled: the HttpOnly cookie is its only store. */
export interface LoginResponse {
	token: string;
	expires_at?: string;
	user: UserDto;
	mfa_required?: boolean;
	mfa_token?: string;
	mfa_expires_at?: string;
	mfa_reset?: boolean;
}

export interface AccountDto {
	owner: UserSummaryDto;
	permission: string;
}

export interface GrantDto {
	reader: UserSummaryDto;
	level?: string;
	created_at?: string;
}

export interface SettingsDto {
	currency_code: string;
	currency_symbol: string;
	theme: string;
	locale: string;
	issuer_name?: string;
	issuer_document?: string;
	issuer_address?: string;
	issuer_phone?: string;
	issuer_email?: string;
}

export interface SmtpDto {
	host: string;
	port: number;
	tls: string;
	username?: string;
	/** Request only: the server never returns it. */
	password?: string;
	from_email: string;
	from_name?: string;
	enabled: boolean;
	password_set?: boolean;
	/** Response only. */
	auth_method?: string;
	oauth_email?: string | null;
	oauth_status?: string | null;
}

export interface MailSenderDto extends SmtpDto {
	id: number;
	name: string;
	is_default: boolean;
}

export interface MailTemplateDto {
	id: number;
	name: string;
	subject: string;
	body: string;
	is_default: boolean;
}

export interface MailTemplateVariableDto {
	name: string;
	description: string;
	example: string;
}

export interface MailTemplatePreviewDto {
	subject: string;
	body: string;
}

export interface MailSenderListDto {
	senders: MailSenderDto[];
	microsoft_available: boolean;
}

export interface MicrosoftConnectDto {
	session_id: string;
	user_code: string;
	verification_uri: string;
	expires_at: string;
	interval: number;
}

export interface MicrosoftPollDto {
	status: string;
	sender: MailSenderDto | null;
	message: string | null;
}

export interface ClientDto {
	id: number;
	name: string;
	document_type?: string;
	document_number?: string;
	email?: string;
	billing_email?: string;
	phone?: string;
	address?: string;
	city?: string;
	/** How many invoices the client has (voided ones included). */
	invoice_count?: number;
}

export interface TaxDto {
	id: number;
	name: string;
	rate: number;
	is_default?: boolean;
	active?: boolean;
	/** How many invoices use the tax. */
	invoice_count?: number;
}

export interface WithholdingDto {
	id: number;
	name: string;
	rate: number;
	/** How many invoices use the withholding. */
	invoice_count?: number;
	base?: string;
	base_tax_id?: number | null;
	subtrahend?: number | null;
	subtrahend_currency_code?: string | null;
	subtrahend_currency_symbol?: string | null;
	subtrahend_kind?: string;
	subtrahend_factor?: number | null;
	is_default?: boolean;
	active?: boolean;
}

export interface InvoiceDto {
	id: number;
	direction?: string;
	invoice_number: string;
	supplier_reference?: string | null;
	payment?: { date: string; reference?: string | null } | null;
	fiscal?: boolean;
	date: string;
	client_id: number;
	notes?: string;
	currency_code: string;
	currency_symbol?: string;
	exchange_rate: number;
	rate_currency_code: string;
	rate_currency_symbol?: string;
	exchange_rate_source?: string | null;
	amounts_in?: string;
	/** The rounding rule the server computed this invoice with (1 or 2); absent on an older server, which reads as 1. Read only: it is never sent. */
	amounts_version?: number;
	attach_pdf?: boolean;
	items?: { id?: number | null; description: string; quantity: number; unit_price: number; base_unit_price?: number | null }[];
	taxes?: { id?: number | null; tax_id?: number | null; key?: string; name: string; rate: number }[];
	withholdings?: { id?: number | null; withholding_id?: number | null; name: string; rate: number; base?: string; base_tax_key?: string | null; subtrahend?: number | null; subtrahend_currency_code?: string | null; subtrahend_currency_symbol?: string | null; subtrahend_converted?: number | null; subtrahend_kind?: string; subtrahend_factor?: number | null; tax_unit_value?: number | null; amount?: number }[];
	status?: string;
	emailed_at?: string | null;
	emailed_to?: string | null;
	email_mode?: string | null;
	email_error?: string | null;
	recurring_invoice_id?: number | null;
	email_cc?: string[];
	email_bcc?: string[];
	email_sender_id?: number | null;
	emailed_via?: string | null;
	email_template_id?: number | null;
	emailed_template?: string | null;
	email_unconfirmed?: boolean;
}

export interface ExportDto {
	id: number;
	kind?: string | null;
	direction?: string | null;
	status?: string | null;
	file_name?: string | null;
	invoice_count?: number | null;
	record_count?: number | null;
	size_bytes?: number | null;
	created_at?: string | null;
	finished_at?: string | null;
	expires_at?: string | null;
	error_code?: string | null;
}

export interface AttachmentDto {
	id: number;
	invoice_id: number;
	file_name: string;
	content_type?: string;
	size_bytes?: number;
	created_at?: string;
	send_by_email?: boolean;
}

export const toUserSummary = (dto: UserSummaryDto): UserSummary => ({
	id: dto.id,
	username: dto.username,
	displayName: dto.display_name ?? ''
});

export const toUser = (dto: UserDto): User => ({
	...toUserSummary(dto),
	role: parseRole(dto.role ?? ''),
	adminGranted: dto.admin_granted ?? false,
	canAdmin: dto.can_admin ?? (dto.role === 'admin' || dto.admin_granted === true),
	disabled: dto.disabled ?? false,
	mustChangePassword: dto.must_change_password ?? false,
	createdAt: dto.created_at ?? '',
	email: dto.email ?? null,
	emailVerified: dto.email_verified ?? false,
	mfaEnabled: dto.mfa_enabled ?? false,
	hasPasskeys: dto.has_passkeys ?? false
});

export const fromNewUser = (user: NewUser) => ({
	username: user.username,
	display_name: user.displayName,
	password: user.password,
	role: user.role
});

export const toAccount = (dto: AccountDto): AccountAccess => ({
	owner: toUserSummary(dto.owner),
	permission: parsePermission(dto.permission)
});

export const toGrant = (dto: GrantDto): Grant => ({
	reader: toUserSummary(dto.reader),
	level: parseGrantLevel(dto.level ?? ''),
	createdAt: dto.created_at ?? ''
});

export const toSettings = (dto: SettingsDto): AppSettings => ({
	currencyCode: dto.currency_code,
	currencySymbol: dto.currency_symbol,
	theme: parseTheme(dto.theme),
	locale: parseLocaleOrDefault(dto.locale),
	issuerName: dto.issuer_name ?? '',
	issuerDocument: dto.issuer_document ?? '',
	issuerAddress: dto.issuer_address ?? '',
	issuerPhone: dto.issuer_phone ?? '',
	issuerEmail: dto.issuer_email ?? ''
});

export const fromSettings = (settings: AppSettings): SettingsDto => ({
	currency_code: settings.currencyCode,
	currency_symbol: settings.currencySymbol,
	theme: settings.theme,
	locale: settings.locale,
	issuer_name: settings.issuerName,
	issuer_document: settings.issuerDocument,
	issuer_address: settings.issuerAddress,
	issuer_phone: settings.issuerPhone,
	issuer_email: settings.issuerEmail
});

export const toSmtp = (dto: SmtpDto): SmtpSettings => ({
	host: dto.host,
	port: dto.port,
	tls: parseSmtpTls(dto.tls),
	username: dto.username ?? '',
	fromEmail: dto.from_email,
	fromName: dto.from_name ?? '',
	enabled: dto.enabled,
	passwordSet: dto.password_set ?? false,
	authMethod: dto.auth_method === 'microsoft' ? 'microsoft' : 'password',
	oauthEmail: dto.oauth_email ?? null,
	oauthStatus: dto.oauth_status === 'connected' || dto.oauth_status === 'reconnect_required' ? dto.oauth_status : null
});

export const toMailSender = (dto: MailSenderDto): MailSender => ({
	...toSmtp(dto),
	id: dto.id,
	name: dto.name,
	isDefault: dto.is_default
});

export const toMailSenderList = (dto: MailSenderListDto): MailSenderList => ({
	senders: dto.senders.map(toMailSender),
	microsoftAvailable: dto.microsoft_available
});

export const toMailTemplate = (dto: MailTemplateDto): MailTemplate => ({
	id: dto.id,
	name: dto.name,
	subject: dto.subject,
	body: dto.body,
	isDefault: dto.is_default
});

export const toMailTemplateList = (dto: { templates: MailTemplateDto[] }): MailTemplate[] => dto.templates.map(toMailTemplate);

export const toMailTemplateVariables = (dto: { variables: MailTemplateVariableDto[] }): MailTemplateVariable[] =>
	dto.variables.map((item) => ({ name: item.name, description: item.description, example: item.example }));

export const toMailTemplatePreview = (dto: MailTemplatePreviewDto): MailTemplatePreview => ({ subject: dto.subject, body: dto.body });

/** Only the editable fields travel; the id and the default flag are server-owned. */
export const fromMailTemplate = (draft: MailTemplateDraft): MailTemplatePreviewDto & { name: string } => ({
	name: draft.name,
	subject: draft.subject,
	body: draft.body
});

export const toMicrosoftConnect = (dto: MicrosoftConnectDto): MicrosoftConnectSession => ({
	sessionId: dto.session_id,
	userCode: dto.user_code,
	verificationUri: dto.verification_uri,
	expiresAt: dto.expires_at,
	interval: dto.interval
});

const POLL_STATUSES: MicrosoftPollStatus[] = ['pending', 'connected', 'expired', 'declined', 'failed'];

export const toMicrosoftPoll = (dto: MicrosoftPollDto): MicrosoftPollResult => ({
	status: POLL_STATUSES.find((status) => status === dto.status) ?? 'failed',
	sender: dto.sender ? toMailSender(dto.sender) : null,
	message: dto.message ?? null
});

/** The password is sent only when the user typed one; empty keeps the stored password. */
export const fromSmtp = (smtp: SmtpSettings, password: string): SmtpDto => ({
	host: smtp.host.trim(),
	port: smtp.port,
	tls: smtp.tls,
	username: smtp.username.trim(),
	from_email: smtp.fromEmail.trim(),
	from_name: smtp.fromName.trim(),
	enabled: smtp.enabled,
	...(password === '' ? {} : { password })
});

/** Sends the name too; the server-owned fields (id, default, OAuth) never go back. */
export const fromMailSender = (draft: MailSenderDraft, password: string): Omit<MailSenderDto, 'id' | 'is_default'> => ({
	name: draft.name.trim(),
	...fromSmtp(draft, password)
});

export const toClient = (dto: ClientDto): Client => ({
	id: dto.id,
	name: dto.name,
	documentType: dto.document_type ?? '',
	documentNumber: dto.document_number ?? '',
	email: dto.email ?? '',
	billingEmail: dto.billing_email ?? '',
	phone: dto.phone ?? '',
	address: dto.address ?? '',
	city: dto.city ?? '',
	invoiceCount: dto.invoice_count ?? 0
});

export const fromClient = (client: Client) => ({
	name: client.name,
	document_type: client.documentType,
	document_number: client.documentNumber,
	email: client.email,
	billing_email: client.billingEmail,
	phone: client.phone,
	address: client.address,
	city: client.city
});

export const toTax = (dto: TaxDto): Tax => ({
	id: dto.id,
	name: dto.name,
	rate: dto.rate,
	isDefault: dto.is_default ?? false,
	active: dto.active ?? false,
	invoiceCount: dto.invoice_count ?? 0
});

export const fromTax = (tax: Tax) => ({
	name: tax.name,
	rate: tax.rate,
	is_default: tax.isDefault,
	active: tax.active
});

export const toWithholding = (dto: WithholdingDto): Withholding => ({
	id: dto.id,
	name: dto.name,
	rate: dto.rate,
	base: parseWithholdingBase(dto.base ?? ''),
	baseTaxId: dto.base_tax_id ?? null,
	subtrahend: dto.subtrahend ?? null,
	subtrahendCurrencyCode: dto.subtrahend_currency_code ?? null,
	subtrahendCurrencySymbol: dto.subtrahend_currency_symbol ?? null,
	subtrahendKind: inferSubtrahendKind(dto.subtrahend_kind, dto.subtrahend),
	subtrahendFactor: dto.subtrahend_factor ?? null,
	isDefault: dto.is_default ?? false,
	active: dto.active ?? false,
	invoiceCount: dto.invoice_count ?? 0
});

export const fromWithholding = (withholding: Withholding) => {
	const kind = inferSubtrahendKind(withholding.subtrahendKind, withholding.subtrahend);
	const fixed = kind === 'fixed';
	return {
		name: withholding.name,
		rate: withholding.rate,
		base: withholding.base,
		base_tax_id: withholding.base === 'tax' ? (withholding.baseTaxId ?? null) : null,
		subtrahend: fixed ? (withholding.subtrahend ?? null) : null,
		subtrahend_currency_code: fixed ? (withholding.subtrahendCurrencyCode ?? null) : null,
		subtrahend_currency_symbol: fixed ? (withholding.subtrahendCurrencySymbol ?? null) : null,
		subtrahend_kind: kind,
		subtrahend_factor: kind === 'tax_unit_factor' ? (withholding.subtrahendFactor ?? null) : null,
		is_default: withholding.isDefault,
		active: withholding.active
	};
};

type ItemDto = NonNullable<InvoiceDto['items']>[number];
type TaxLineDto = NonNullable<InvoiceDto['taxes']>[number];
type WithholdingLineDto = NonNullable<InvoiceDto['withholdings']>[number];

export const toInvoiceItems = (items: ItemDto[] | undefined, invoiceId: number | null): InvoiceItem[] =>
	(items ?? []).map((item) => ({
		id: item.id ?? null,
		invoiceId,
		description: item.description,
		quantity: item.quantity,
		unitPrice: item.unit_price,
		baseUnitPrice: item.base_unit_price ?? null
	}));

export const toInvoiceTaxes = (taxes: TaxLineDto[] | undefined): InvoiceTax[] =>
	(taxes ?? []).map((tax, index) => ({
		id: tax.id ?? null,
		taxId: tax.tax_id ?? null,
		key: tax.key || `t${index + 1}`,
		name: tax.name,
		rate: tax.rate
	}));

export const toInvoiceWithholdings = (list: WithholdingLineDto[] | undefined): InvoiceWithholding[] =>
	(list ?? []).map((item) => ({
		id: item.id ?? null,
		withholdingId: item.withholding_id ?? null,
		name: item.name,
		rate: item.rate,
		base: parseWithholdingBase(item.base ?? ''),
		baseTaxKey: item.base_tax_key ?? null,
		subtrahend: item.subtrahend ?? null,
		subtrahendCurrencyCode: item.subtrahend_currency_code ?? null,
		subtrahendCurrencySymbol: item.subtrahend_currency_symbol ?? null,
		subtrahendKind: inferSubtrahendKind(item.subtrahend_kind, item.subtrahend),
		subtrahendFactor: item.subtrahend_factor ?? null,
		taxUnitValue: item.tax_unit_value ?? null
	}));

export const fromInvoiceItems = (items: InvoiceItem[]) =>
	items.map((item) => ({ description: item.description, quantity: item.quantity, unit_price: item.unitPrice }));

/** A note's lines: a base note sends each base price with its converted unit price (the server recomputes it, with the current version, as saving always does). */
const fromInvoiceNoteItems = (invoice: Invoice) =>
	invoice.items.map((item) => ({
		description: item.description,
		quantity: item.quantity,
		unit_price: invoice.amountsIn === 'base' ? convertedUnitPrice(item.baseUnitPrice ?? 0, invoice.exchangeRate, CURRENT_AMOUNTS_VERSION) : item.unitPrice,
		base_unit_price: invoice.amountsIn === 'base' ? (item.baseUnitPrice ?? null) : null
	}));

export const fromInvoiceTaxes = (taxes: InvoiceTax[]) =>
	taxes.map((tax) => ({ tax_id: tax.taxId, key: tax.key, name: tax.name, rate: tax.rate }));

export const fromInvoiceWithholdings = (list: InvoiceWithholding[]) =>
	list.map((item) => ({
		withholding_id: item.withholdingId,
		name: item.name,
		rate: item.rate,
		base: item.base,
		base_tax_key: item.base === 'tax' ? (item.baseTaxKey ?? null) : null,
		subtrahend: item.subtrahend ?? null,
		subtrahend_currency_code: item.subtrahendCurrencyCode ?? null,
		subtrahend_currency_symbol: item.subtrahendCurrencySymbol ?? null,
		subtrahend_kind: inferSubtrahendKind(item.subtrahendKind, item.subtrahend),
		subtrahend_factor: item.subtrahendKind === 'tax_unit_factor' ? (item.subtrahendFactor ?? null) : null
	}));

export const toInvoice = (dto: InvoiceDto): Invoice => ({
	id: dto.id,
	direction: parseInvoiceDirection(dto.direction ?? ''),
	invoiceNumber: dto.invoice_number,
	supplierReference: dto.supplier_reference ?? '',
	payment: dto.payment ? { date: dto.payment.date, reference: dto.payment.reference ?? null } : null,
	fiscal: dto.fiscal ?? true,
	date: dto.date,
	clientId: dto.client_id,
	notes: dto.notes ?? '',
	currencyCode: dto.currency_code,
	currencySymbol: dto.currency_symbol ?? '',
	exchangeRate: dto.exchange_rate,
	rateCurrencyCode: dto.rate_currency_code,
	rateCurrencySymbol: dto.rate_currency_symbol ?? '',
	exchangeRateSource: parseRateSource(dto.exchange_rate_source),
	amountsIn: parseAmountsIn(dto.amounts_in),
	amountsVersion: parseAmountsVersion(dto.amounts_version),
	attachPdf: dto.attach_pdf ?? true,
	items: toInvoiceItems(dto.items, dto.id),
	taxes: toInvoiceTaxes(dto.taxes),
	withholdings: toInvoiceWithholdings(dto.withholdings),
	status: parseInvoiceStatus(dto.status ?? ''),
	recurringInvoiceId: dto.recurring_invoice_id ?? null,
	email: {
		sentAt: dto.emailed_at ?? null,
		sentTo: dto.emailed_to ?? null,
		mode: parseEmailMode(dto.email_mode),
		error: dto.email_error ?? null,
		emailedVia: dto.emailed_via ?? null,
		emailedTemplate: dto.emailed_template ?? null,
		unconfirmed: dto.email_unconfirmed ?? false
	},
	emailSenderId: dto.email_sender_id ?? null,
	emailTemplateId: dto.email_template_id ?? null,
	emailCc: dto.email_cc ?? [],
	emailBcc: dto.email_bcc ?? []
});

export interface DisplayTotalsDto {
	currency_code: string;
	converted: number;
	others?: { code: string; symbol?: string; amount: number }[];
}

export interface InvoicePageDto {
	invoices: InvoiceDto[];
	page: number;
	page_size: number;
	count: number;
	totals: DisplayTotalsDto;
	ids: number[];
	ids_limit: number;
	ids_truncated: boolean;
}

export interface DirectionSummaryDto {
	count: number;
	month_count: number;
	month: DisplayTotalsDto;
	total: DisplayTotalsDto;
	pending: DisplayTotalsDto;
	monthly: { year: number; month: number; total: number }[];
	recent: InvoiceDto[];
}

export interface InvoiceSummaryDto {
	display_currency: string;
	today: string;
	partly_converted: boolean;
	net_balance: number;
	issued: DirectionSummaryDto;
	received: DirectionSummaryDto;
	recent: InvoiceDto[];
}

const toDisplayTotals = (totals: DisplayTotalsDto): DisplayTotals => ({
	converted: totals.converted,
	others: (totals.others ?? []).map((other) => ({ code: other.code, symbol: other.symbol ?? '', amount: other.amount }))
});

export const toInvoicePage = (page: InvoicePageDto): InvoicePage => ({
	invoices: page.invoices.map(toInvoice),
	page: page.page,
	pageSize: page.page_size,
	count: page.count,
	totals: toDisplayTotals(page.totals),
	ids: page.ids,
	idsLimit: page.ids_limit,
	idsTruncated: page.ids_truncated
});

const toDirectionSummary = (summary: DirectionSummaryDto): DirectionSummary => ({
	count: summary.count,
	monthCount: summary.month_count,
	month: toDisplayTotals(summary.month),
	total: toDisplayTotals(summary.total),
	pending: toDisplayTotals(summary.pending),
	monthly: summary.monthly.map((month) => ({ year: month.year, month: month.month, total: month.total })),
	recent: summary.recent.map(toInvoice)
});

export const toInvoiceSummary = (summary: InvoiceSummaryDto): InvoiceSummary => ({
	displayCurrency: summary.display_currency,
	today: summary.today,
	partlyConverted: summary.partly_converted,
	netBalance: summary.net_balance,
	issued: toDirectionSummary(summary.issued),
	received: toDirectionSummary(summary.received),
	recent: summary.recent.map(toInvoice)
});

export const fromInvoice = (invoice: Invoice) => ({
	direction: invoice.direction,
	// The server assigns every number and ignores a sent one; only the supplier reference of payment notes is written.
	...(invoice.direction === 'received' ? { supplier_reference: invoice.supplierReference.trim() } : {}),
	fiscal: invoice.fiscal,
	date: invoice.date,
	client_id: invoice.clientId,
	notes: invoice.notes,
	currency_code: invoice.currencyCode,
	currency_symbol: invoice.currencySymbol,
	exchange_rate: invoice.exchangeRate,
	rate_currency_code: invoice.rateCurrencyCode,
	rate_currency_symbol: invoice.rateCurrencySymbol,
	exchange_rate_source: invoice.exchangeRateSource,
	amounts_in: invoice.amountsIn,
	attach_pdf: invoice.attachPdf,
	items: fromInvoiceNoteItems(invoice),
	taxes: fromInvoiceTaxes(invoice.taxes),
	withholdings: fromInvoiceWithholdings(invoice.withholdings)
});

export const toExport = (dto: ExportDto): Export => ({
	id: dto.id,
	kind: parseExportKind(dto.kind ?? ''),
	direction: parseInvoiceDirection(dto.direction ?? ''),
	status: parseExportStatus(dto.status ?? ''),
	fileName: dto.file_name ?? '',
	invoiceCount: dto.invoice_count ?? 0,
	recordCount: dto.record_count ?? dto.invoice_count ?? 0,
	sizeBytes: dto.size_bytes ?? null,
	createdAt: dto.created_at ?? '',
	finishedAt: dto.finished_at ?? null,
	expiresAt: dto.expires_at ?? null,
	errorCode: dto.error_code ?? null
});

export const toAttachment = (dto: AttachmentDto): Attachment => ({
	id: dto.id,
	invoiceId: dto.invoice_id,
	fileName: dto.file_name,
	contentType: dto.content_type ?? '',
	sizeBytes: dto.size_bytes ?? 0,
	createdAt: dto.created_at ?? '',
	sendByEmail: dto.send_by_email ?? false
});

export interface BackupSettingsDto {
	enabled: boolean;
	frequency: string;
	weekday?: string | null;
	day_of_month?: number | null;
	time: string;
	timezone: string;
	retention: number;
	next_run_at?: string | null;
}

export interface BackupDto {
	id: number;
	kind?: string | null;
	status?: string | null;
	file_name?: string | null;
	size_bytes?: number | null;
	sha256?: string | null;
	error?: string | null;
	created_by?: number | null;
	created_at?: string | null;
	started_at?: string | null;
	finished_at?: string | null;
}

export const toBackupSettings = (dto: BackupSettingsDto): BackupSettings => ({
	enabled: dto.enabled,
	frequency: parseBackupFrequency(dto.frequency),
	weekday: parseWeekday(dto.weekday),
	dayOfMonth: dto.day_of_month ?? null,
	time: dto.time,
	timezone: dto.timezone,
	retention: dto.retention,
	nextRunAt: dto.next_run_at ?? null
});

/** The server derives `next_run_at`; it is never sent. */
export const fromBackupSettings = (settings: BackupSettings): Omit<BackupSettingsDto, 'next_run_at'> => ({
	enabled: settings.enabled,
	frequency: settings.frequency,
	weekday: settings.frequency === 'weekly' ? settings.weekday : null,
	day_of_month: settings.frequency === 'monthly' ? settings.dayOfMonth : null,
	time: settings.time,
	timezone: settings.timezone.trim(),
	retention: settings.retention
});

export const toBackup = (dto: BackupDto): Backup => ({
	id: dto.id,
	kind: parseBackupKind(dto.kind ?? ''),
	status: parseBackupStatus(dto.status ?? ''),
	fileName: dto.file_name ?? null,
	sizeBytes: dto.size_bytes ?? null,
	sha256: dto.sha256 ?? null,
	error: dto.error ?? null,
	createdBy: dto.created_by ?? null,
	createdAt: dto.created_at ?? '',
	startedAt: dto.started_at ?? null,
	finishedAt: dto.finished_at ?? null
});

export interface RateSuggestionDto {
	available?: boolean;
	rate?: number;
	source?: string;
	source_url?: string;
	fetched_at?: string;
	age_seconds?: number;
	stale?: boolean;
	reason?: string;
}

/** Anything but a complete, positive suggestion is "unavailable". */
export const toRateSuggestion = (dto: RateSuggestionDto): RateSuggestion => {
	if (dto?.available !== true) return { available: false, reason: dto?.reason ?? 'source_unavailable' };
	if (typeof dto.rate !== 'number' || !Number.isFinite(dto.rate) || dto.rate <= 0 || !dto.source || !dto.fetched_at) {
		return RATE_UNAVAILABLE;
	}
	const suggestion: RateSuggestion = {
		available: true,
		rate: dto.rate,
		source: dto.source,
		sourceUrl: dto.source_url ?? '',
		fetchedAt: dto.fetched_at
	};
	if (typeof dto.age_seconds === 'number' && Number.isFinite(dto.age_seconds) && dto.age_seconds >= 0) {
		suggestion.ageSeconds = dto.age_seconds;
	}
	if (typeof dto.stale === 'boolean') suggestion.stale = dto.stale;
	return suggestion;
};

export interface SystemMailDto {
	configured?: boolean;
	host?: string;
	port?: number;
	tls?: string;
	username?: string;
	from_email?: string;
	from_name?: string;
	enabled?: boolean;
	password_set?: boolean;
	updated_at?: string | null;
	updated_by?: number | null;
}

export const toSystemMail = (dto: SystemMailDto): SystemMail => ({
	configured: dto.configured ?? false,
	host: dto.host ?? '',
	port: dto.port ?? 587,
	tls: parseSmtpTls(dto.tls ?? ''),
	username: dto.username ?? '',
	fromEmail: dto.from_email ?? '',
	fromName: dto.from_name ?? '',
	enabled: dto.enabled ?? false,
	passwordSet: dto.password_set ?? false,
	updatedAt: dto.updated_at ?? null,
	updatedBy: dto.updated_by ?? null
});
