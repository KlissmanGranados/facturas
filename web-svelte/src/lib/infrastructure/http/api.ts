import type {
	AccountAccess,
	AppSettings,
	Attachment,
	Backup,
	BackupSettings,
	BankSyncConfig,
	BankSyncConfigSummary,
	BankSyncCycle,
	BankSyncCycleDetail,
	BankSyncOffer,
	BankSyncRun,
	BankSyncSavePayload,
	BankSyncSettings,
	Paged,
	MicrosoftConnectSession,
	MicrosoftPollResult,
	MailSender,
	MailSenderDraft,
	MailSenderList,
	MailTemplate,
	MailTemplateDraft,
	MailTemplatePreview,
	MailTemplateVariable,
	SmtpTestRequest,
	RecurringInvoice,
	NewTaxUnit,
	TaxUnit,
	RecurringRun,
	GenerateResult,
	BankAccount,
	BankLinks,
	BankMovement,
	Client,
	Export,
	Grant,
	GrantLevel,
	SetupDraft,
	SystemMail,
	SystemMailDraft,
	SystemMailSecret,
	Invoice,
	InvoiceDirection,
	InvoicePage,
	InvoicePageRequest,
	InvoiceSummary,
	InvoiceStatus,
	LinkRequest,
	Locale,
	MovementFilter,
	NewUser,
	Pocket,
	PocketAttachment,
	PocketDraft,
	PocketMovement,
	PocketMovementDraft,
	StatementImport,
	StatementPreview,
	Tax,
	Withholding,
	Passkey,
	User
} from '#lib/domain';
import { DEFAULT_INVOICE_DIRECTION, DEFAULT_LOCALE, RATE_UNAVAILABLE, smtpTestBody, systemMailBody, type RateSuggestion } from '#lib/domain';
import { AppError } from '#lib/application/errors';
import type { Api, InvoiceExportOptions, LoginResult, MfaChallenge, MfaEmailSent, MfaLoginResult, MfaSetup, MovementExportSelection, PasskeyChallenge, PasskeyCredentialJson, SessionGrant } from '#lib/application/ports';
import * as bank from './bank-dto';
import * as bankSync from './bank-sync-dto';
import * as dto from './dto';
import * as pockets from './pocket-dto';
import * as recurring from './recurring-dto';
import * as taxUnits from './tax-unit-dto';
import * as routes from './routes';

const REQUEST_TIMEOUT_MS = 120_000;
const UNAUTHORIZED = 401;

type Query = Record<string, string>;

const toChallenge = (response: dto.PasskeyChallengeDto): PasskeyChallenge => ({ challengeId: response.challenge_id, options: response.options });
type Fetch = typeof fetch;

/** The server defaults to issued, so only received requests carry the parameter. */
function directionQuery(direction: InvoiceDirection): { direction?: InvoiceDirection } {
	return direction === DEFAULT_INVOICE_DIRECTION ? {} : { direction };
}

/** Maps a non-2xx answer to an AppError using the `{ error: { code, message } }` envelope. */
export function mapError(status: number, body: string): AppError {
	let envelope: dto.ErrorEnvelope | null = null;
	try {
		envelope = JSON.parse(body) as dto.ErrorEnvelope;
	} catch {
		envelope = null;
	}
	const message = envelope?.error?.message ?? '';
	if (status === UNAUTHORIZED) return new AppError({ kind: 'unauthorized', message, code: envelope?.error?.code });
	const params = envelope?.error?.params;
	if (message) return new AppError({ kind: 'server', status, code: envelope?.error?.code ?? '', message, ...(params ? { params } : {}) });
	return new AppError({ kind: 'unexpected_response', status });
}

/** REST adapter of every application port, over `fetch`. */
export class HttpApi implements Api {
	private token: string | null = null;
	private locale: Locale = DEFAULT_LOCALE;
	private readonly base: string;

	constructor(
		server = '',
		private readonly fetcher: Fetch = (...args) => fetch(...args)
	) {
		this.base = routes.baseUrl(server);
	}

	setToken(token: string | null): void {
		this.token = token;
	}

	setLocale(locale: Locale): void {
		this.locale = locale;
	}

	private async send(method: string, path: string, init: { query?: Query; body?: unknown; form?: FormData; signal?: AbortSignal } = {}): Promise<Response> {
		const query = init.query && Object.keys(init.query).length > 0 ? `?${new URLSearchParams(init.query)}` : '';
		const headers: Record<string, string> = { 'Accept-Language': this.locale };
		if (this.token) headers.Authorization = `Bearer ${this.token}`;
		let body: BodyInit | undefined;
		if (init.form) body = init.form;
		else if (init.body !== undefined) {
			headers['Content-Type'] = 'application/json';
			body = JSON.stringify(init.body);
		}
		let response: Response;
		try {
			response = await this.fetcher(`${this.base}${path}${query}`, {
				method,
				headers,
				body,
				// The caller's signal (a superseded search) and the timeout both end the request; only the caller's is a cancellation.
				signal: init.signal ? AbortSignal.any([init.signal, AbortSignal.timeout(REQUEST_TIMEOUT_MS)]) : AbortSignal.timeout(REQUEST_TIMEOUT_MS)
			});
		} catch (error) {
			if (init.signal?.aborted) throw new AppError({ kind: 'cancelled' });
			throw new AppError({ kind: 'transport', detail: error instanceof Error ? error.message : String(error) });
		}
		if (response.ok) return response;
		throw mapError(response.status, await response.text().catch(() => ''));
	}

	private async json<T>(response: Response, signal?: AbortSignal): Promise<T> {
		try {
			return (await response.json()) as T;
		} catch {
			// Aborted while the body was still arriving.
			if (signal?.aborted) throw new AppError({ kind: 'cancelled' });
			throw new AppError({ kind: 'unexpected_response', status: response.status });
		}
	}

	private async blob(response: Response): Promise<Blob> {
		try {
			return await response.blob();
		} catch {
			throw new AppError({ kind: 'unexpected_response', status: response.status });
		}
	}

	private async get<T>(path: string, query?: Query, signal?: AbortSignal): Promise<T> {
		return this.json<T>(await this.send('GET', path, { query, signal }), signal);
	}

	private async write<T>(method: string, path: string, body: unknown): Promise<T> {
		return this.json<T>(await this.send(method, path, { body }));
	}

	private async remove(path: string): Promise<void> {
		await this.send('DELETE', path);
	}

	async login(username: string, password: string): Promise<LoginResult | MfaChallenge> {
		const response = await this.write<dto.LoginResponse>('POST', routes.AUTH_LOGIN, { username, password });
		if (response.mfa_required) {
			return { mfaRequired: true, mfaToken: response.mfa_token ?? '', mfaExpiresAt: response.mfa_expires_at ?? '' };
		}
		return { token: response.token, expiresAt: response.expires_at ?? '', user: dto.toUser(response.user) };
	}

	async loginMfa(mfaToken: string, code: string): Promise<MfaLoginResult> {
		return this.mfaLogin(routes.AUTH_MFA, mfaToken, code);
	}

	async sendMfaEmail(mfaToken: string): Promise<MfaEmailSent> {
		const response = await this.write<dto.MfaEmailResponse>('POST', routes.AUTH_MFA_EMAIL, { mfa_token: mfaToken });
		return { emailHint: response.email_hint ?? '', expiresAt: response.expires_at ?? '' };
	}

	async recoverMfa(mfaToken: string, code: string): Promise<MfaLoginResult> {
		return this.mfaLogin(routes.AUTH_MFA_RECOVER, mfaToken, code);
	}

	/** Both second-step endpoints answer a normal login; the refresh token stays in the cookie. */
	private async mfaLogin(path: string, mfaToken: string, code: string): Promise<MfaLoginResult> {
		const response = await this.write<dto.LoginResponse>('POST', path, { mfa_token: mfaToken, code });
		return {
			token: response.token,
			expiresAt: response.expires_at ?? '',
			user: dto.toUser(response.user),
			mfaReset: response.mfa_reset === true
		};
	}

	async setEmail(email: string): Promise<User> {
		return dto.toUser(await this.write<dto.UserDto>('PUT', routes.ME_EMAIL, { email }));
	}

	async verifyEmail(code: string): Promise<User> {
		return dto.toUser(await this.write<dto.UserDto>('POST', routes.ME_EMAIL_VERIFY, { code }));
	}

	async passkeyLoginStart(): Promise<PasskeyChallenge> {
		return toChallenge(await this.write<dto.PasskeyChallengeDto>('POST', routes.AUTH_PASSKEY_START, {}));
	}

	async passkeyLoginFinish(challengeId: string, credential: PasskeyCredentialJson): Promise<LoginResult> {
		const response = await this.write<dto.LoginResponse>('POST', routes.AUTH_PASSKEY_FINISH, { challenge_id: challengeId, credential });
		return { token: response.token, expiresAt: response.expires_at ?? '', user: dto.toUser(response.user) };
	}

	async listPasskeys(): Promise<Passkey[]> {
		return (await this.get<dto.PasskeyDto[]>(routes.ME_PASSKEYS)).map(dto.toPasskey);
	}

	async passkeyRegisterStart(password: string): Promise<PasskeyChallenge> {
		return toChallenge(await this.write<dto.PasskeyChallengeDto>('POST', routes.ME_PASSKEY_REGISTER_START, { password }));
	}

	async passkeyRegisterFinish(challengeId: string, name: string, credential: PasskeyCredentialJson): Promise<Passkey> {
		return dto.toPasskey(await this.write<dto.PasskeyDto>('POST', routes.ME_PASSKEY_REGISTER_FINISH, { challenge_id: challengeId, name, credential }));
	}

	async deletePasskey(id: string): Promise<void> {
		await this.remove(`${routes.ME_PASSKEYS}/${encodeURIComponent(id)}`);
	}

	async mfaSetup(): Promise<MfaSetup> {
		const setup = await this.json<dto.MfaSetupResponse>(await this.send('POST', routes.ME_MFA_SETUP));
		return { secret: setup.secret, otpauthUrl: setup.otpauth_url, qrPngBase64: setup.qr_png_base64 };
	}

	async mfaEnable(password: string, code: string): Promise<User> {
		return dto.toUser(await this.write<dto.UserDto>('POST', routes.ME_MFA_ENABLE, { password, code }));
	}

	async mfaDisableEmail(): Promise<MfaEmailSent> {
		const response = await this.json<dto.MfaEmailResponse>(await this.send('POST', routes.ME_MFA_DISABLE_EMAIL));
		return { emailHint: response.email_hint ?? '', expiresAt: response.expires_at ?? '' };
	}

	async mfaDisable(password: string, emailCode: string): Promise<User> {
		return dto.toUser(await this.write<dto.UserDto>('POST', routes.ME_MFA_DISABLE, { password, email_code: emailCode }));
	}

	/** Renews the token; the refresh token travels in the HttpOnly cookie, the body stays empty. */
	async refresh(): Promise<SessionGrant> {
		const response = await this.write<dto.LoginResponse>('POST', routes.AUTH_REFRESH, {});
		return { token: response.token, expiresAt: response.expires_at ?? '' };
	}

	async logout(): Promise<void> {
		await this.send('POST', routes.AUTH_LOGOUT);
	}

	async me(): Promise<User> {
		return dto.toUser(await this.get<dto.UserDto>(routes.ME));
	}

	async listUsers(): Promise<User[]> {
		return (await this.get<dto.UserDto[]>(routes.USERS)).map(dto.toUser);
	}

	async createUser(user: NewUser): Promise<User> {
		return dto.toUser(await this.write<dto.UserDto>('POST', routes.USERS, dto.fromNewUser(user)));
	}

	async accounts(): Promise<AccountAccess[]> {
		return (await this.get<dto.AccountDto[]>(routes.ACCOUNTS)).map(dto.toAccount);
	}

	async grants(accountId: number | null): Promise<Grant[]> {
		return (await this.get<dto.GrantDto[]>(routes.grantsOf(accountId))).map(dto.toGrant);
	}

	async grant(accountId: number | null, username: string, level: GrantLevel): Promise<Grant> {
		return dto.toGrant(await this.write<dto.GrantDto>('POST', routes.grantsOf(accountId), { username, level }));
	}

	async setGrantLevel(accountId: number | null, readerId: number, level: GrantLevel): Promise<Grant> {
		return dto.toGrant(await this.write<dto.GrantDto>('PUT', routes.grantOf(accountId, readerId), { level }));
	}

	revoke(accountId: number | null, readerId: number): Promise<void> {
		return this.remove(routes.grantOf(accountId, readerId));
	}

	async changePassword(currentPassword: string, newPassword: string): Promise<User> {
		return dto.toUser(await this.write<dto.UserDto>('PUT', routes.ME_PASSWORD, { current_password: currentPassword, new_password: newPassword }));
	}

	async setupNeeded(): Promise<boolean> {
		return (await this.get<{ needs_setup?: boolean }>(routes.SETUP_STATUS)).needs_setup === true;
	}

	async createFirstAdmin(draft: SetupDraft): Promise<User> {
		const body = { token: draft.token.trim(), username: draft.username.trim(), display_name: draft.displayName.trim(), password: draft.password };
		return dto.toUser(await this.write<dto.UserDto>('POST', routes.SETUP_ADMIN, body));
	}

	async setUserDisabled(userId: number, disabled: boolean): Promise<User> {
		return dto.toUser(await this.write<dto.UserDto>('PUT', routes.userStatus(userId), { disabled }));
	}

	async setUserPassword(userId: number, password: string): Promise<User> {
		return dto.toUser(await this.write<dto.UserDto>('PUT', routes.userPassword(userId), { password }));
	}

	async setUserAdmin(userId: number, granted: boolean): Promise<User> {
		return dto.toUser(await this.write<dto.UserDto>('PUT', routes.userAdmin(userId), { granted }));
	}

	async getSystemMail(): Promise<SystemMail> {
		return dto.toSystemMail(await this.get<dto.SystemMailDto>(routes.ADMIN_MAIL_SETTINGS));
	}

	async saveSystemMail(draft: SystemMailDraft, secret: SystemMailSecret): Promise<SystemMail> {
		return dto.toSystemMail(await this.write<dto.SystemMailDto>('PUT', routes.ADMIN_MAIL_SETTINGS, systemMailBody(draft, secret)));
	}

	async sendSystemMailTest(to: string, settings?: { draft: SystemMailDraft; secret: SystemMailSecret }): Promise<void> {
		const body = { to: to.trim(), ...(settings ? { settings: systemMailBody(settings.draft, settings.secret) } : {}) };
		await this.send('POST', routes.ADMIN_MAIL_TEST, { body });
	}

	async listClients(accountId: number): Promise<Client[]> {
		return (await this.get<dto.ClientDto[]>(routes.account(accountId, routes.CLIENTS))).map(dto.toClient);
	}

	async createClient(accountId: number, client: Client): Promise<Client> {
		const path = routes.account(accountId, routes.CLIENTS);
		return dto.toClient(await this.write<dto.ClientDto>('POST', path, dto.fromClient(client)));
	}

	async updateClient(accountId: number, client: Client): Promise<Client> {
		if (client.id === null) throw new AppError({ kind: 'unexpected_response', status: 0 });
		const path = routes.accountItem(accountId, routes.CLIENTS, client.id);
		return dto.toClient(await this.write<dto.ClientDto>('PUT', path, dto.fromClient(client)));
	}

	deleteClient(accountId: number, clientId: number): Promise<void> {
		return this.remove(routes.accountItem(accountId, routes.CLIENTS, clientId));
	}

	async listTaxes(accountId: number): Promise<Tax[]> {
		return (await this.get<dto.TaxDto[]>(routes.account(accountId, routes.TAXES))).map(dto.toTax);
	}

	async createTax(accountId: number, tax: Tax): Promise<Tax> {
		const path = routes.account(accountId, routes.TAXES);
		return dto.toTax(await this.write<dto.TaxDto>('POST', path, dto.fromTax(tax)));
	}

	async updateTax(accountId: number, tax: Tax): Promise<Tax> {
		if (tax.id === null) throw new AppError({ kind: 'unexpected_response', status: 0 });
		const path = routes.accountItem(accountId, routes.TAXES, tax.id);
		return dto.toTax(await this.write<dto.TaxDto>('PUT', path, dto.fromTax(tax)));
	}

	deleteTax(accountId: number, taxId: number): Promise<void> {
		return this.remove(routes.accountItem(accountId, routes.TAXES, taxId));
	}

	async listWithholdings(accountId: number): Promise<Withholding[]> {
		return (await this.get<dto.WithholdingDto[]>(routes.account(accountId, routes.WITHHOLDINGS))).map(dto.toWithholding);
	}

	async createWithholding(accountId: number, withholding: Withholding): Promise<Withholding> {
		const path = routes.account(accountId, routes.WITHHOLDINGS);
		return dto.toWithholding(await this.write<dto.WithholdingDto>('POST', path, dto.fromWithholding(withholding)));
	}

	async updateWithholding(accountId: number, withholding: Withholding): Promise<Withholding> {
		if (withholding.id === null) throw new AppError({ kind: 'unexpected_response', status: 0 });
		const path = routes.accountItem(accountId, routes.WITHHOLDINGS, withholding.id);
		return dto.toWithholding(await this.write<dto.WithholdingDto>('PUT', path, dto.fromWithholding(withholding)));
	}

	deleteWithholding(accountId: number, withholdingId: number): Promise<void> {
		return this.remove(routes.accountItem(accountId, routes.WITHHOLDINGS, withholdingId));
	}

	async listInvoicePage(accountId: number, request: InvoicePageRequest, signal?: AbortSignal): Promise<InvoicePage> {
		const query: Query = {};
		const pairs: [string, string][] = [
			['number', request.filter.invoiceNumber],
			['client_document', request.filter.clientDocument],
			['date_from', request.filter.dateFrom],
			['date_to', request.filter.dateTo]
		];
		for (const [name, value] of pairs) if (value.trim()) query[name] = value.trim();
		Object.assign(query, directionQuery(request.direction));
		query.page = String(request.page);
		query.page_size = String(request.pageSize);
		query.sort = request.sort;
		return dto.toInvoicePage(await this.get<dto.InvoicePageDto>(routes.invoiceAction(accountId, routes.INVOICE_PAGE), query, signal));
	}

	async getInvoiceSummary(accountId: number, displayCurrency: string, today: string, signal?: AbortSignal): Promise<InvoiceSummary> {
		const query: Query = { display_currency: displayCurrency, today };
		return dto.toInvoiceSummary(await this.get<dto.InvoiceSummaryDto>(routes.invoiceAction(accountId, routes.INVOICE_SUMMARY), query, signal));
	}

	async getInvoice(accountId: number, invoiceId: number): Promise<Invoice> {
		return dto.toInvoice(await this.get<dto.InvoiceDto>(routes.accountItem(accountId, routes.INVOICES, invoiceId)));
	}

	async nextInvoiceNumber(accountId: number, fiscal = true, direction: InvoiceDirection = 'issued'): Promise<string> {
		// Payment notes have no fiscal choice: the server ignores it for them.
		const query: Record<string, string> = direction === 'received' ? { direction } : { direction, fiscal: String(fiscal) };
		return (await this.get<{ invoice_number: string }>(routes.invoiceAction(accountId, '/next-number'), query)).invoice_number;
	}

	/** Never throws: any failure (network, HTTP, bad body) means "no suggestion". */
	async suggestExchangeRate(rateCurrencyCode: string, currencyCode: string): Promise<RateSuggestion> {
		try {
			const answer = await this.get<dto.RateSuggestionDto>(routes.EXCHANGE_RATE_SUGGESTION, {
				from: rateCurrencyCode,
				to: currencyCode
			});
			return dto.toRateSuggestion(answer);
		} catch {
			return RATE_UNAVAILABLE;
		}
	}

	async createInvoice(accountId: number, invoice: Invoice): Promise<Invoice> {
		const path = routes.account(accountId, routes.INVOICES);
		return dto.toInvoice(await this.write<dto.InvoiceDto>('POST', path, dto.fromInvoice(invoice)));
	}

	async updateInvoice(accountId: number, invoice: Invoice): Promise<Invoice> {
		if (invoice.id === null) throw new AppError({ kind: 'unexpected_response', status: 0 });
		const path = routes.accountItem(accountId, routes.INVOICES, invoice.id);
		return dto.toInvoice(await this.write<dto.InvoiceDto>('PUT', path, dto.fromInvoice(invoice)));
	}

	deleteInvoice(accountId: number, invoiceId: number): Promise<void> {
		return this.remove(routes.accountItem(accountId, routes.INVOICES, invoiceId));
	}

	async downloadInvoicePdf(accountId: number, invoiceId: number): Promise<Blob> {
		return this.blob(await this.send('GET', routes.invoicePdf(accountId, invoiceId)));
	}

	async updateInvoiceStatus(accountId: number, invoiceId: number, status: InvoiceStatus): Promise<Invoice> {
		const path = routes.invoiceStatus(accountId, invoiceId);
		return dto.toInvoice(await this.write<dto.InvoiceDto>('PUT', path, { status }));
	}

	async sendInvoiceEmail(accountId: number, invoiceId: number, senderId?: number, mailTemplateId?: number, confirmResend?: boolean): Promise<Invoice> {
		const choices = {
			...(senderId === undefined ? {} : { sender_id: senderId }),
			...(mailTemplateId === undefined ? {} : { mail_template_id: mailTemplateId }),
			// Only an explicit confirmation of this one send; it is never a default.
			...(confirmResend === true ? { confirm_resend: true } : {})
		};
		const body = Object.keys(choices).length === 0 ? undefined : choices;
		return dto.toInvoice(await this.write<dto.InvoiceDto>('POST', routes.invoiceEmail(accountId, invoiceId), body));
	}

	async requestExport(
		accountId: number,
		invoiceIds: number[],
		localTimestamp: string,
		direction: InvoiceDirection = DEFAULT_INVOICE_DIRECTION,
		options: InvoiceExportOptions = {}
	): Promise<Export> {
		const path = routes.invoiceAction(accountId, '/export');
		const body = {
			invoice_ids: invoiceIds,
			local_timestamp: localTimestamp,
			...(options.kind === 'invoice_csv' ? { direction } : directionQuery(direction)),
			...(options.kind === undefined ? {} : { kind: options.kind }),
			...(options.fileName === undefined ? {} : { file_name: options.fileName })
		};
		return dto.toExport(await this.write<dto.ExportDto>('POST', path, body));
	}

	async requestMovementExport(accountId: number, selection: MovementExportSelection, fileName: string): Promise<Export> {
		const choice = 'movementIds' in selection ? { movement_ids: selection.movementIds } : { filter: bank.movementExportFilter(selection.filter) };
		return dto.toExport(await this.write<dto.ExportDto>('POST', routes.movementExport(accountId), { ...choice, file_name: fileName }));
	}

	async listExports(accountId: number): Promise<Export[]> {
		return (await this.get<dto.ExportDto[]>(routes.account(accountId, routes.EXPORTS))).map(dto.toExport);
	}

	async getExport(accountId: number, exportId: number): Promise<Export> {
		return dto.toExport(await this.get<dto.ExportDto>(routes.accountItem(accountId, routes.EXPORTS, exportId)));
	}

	async downloadExport(accountId: number, exportId: number): Promise<Blob> {
		return this.blob(await this.send('GET', routes.exportDownload(accountId, exportId)));
	}

	deleteExport(accountId: number, exportId: number): Promise<void> {
		return this.remove(routes.accountItem(accountId, routes.EXPORTS, exportId));
	}

	async listAttachments(accountId: number, invoiceId: number): Promise<Attachment[]> {
		return (await this.get<dto.AttachmentDto[]>(routes.attachments(accountId, invoiceId))).map(dto.toAttachment);
	}

	async uploadAttachments(accountId: number, invoiceId: number, files: File[]): Promise<Attachment[]> {
		const form = new FormData();
		for (const file of files) form.append(routes.MULTIPART_FILE_FIELD, file, file.name);
		const response = await this.send('POST', routes.attachments(accountId, invoiceId), { form });
		return (await this.json<dto.AttachmentDto[]>(response)).map(dto.toAttachment);
	}

	async downloadAttachment(accountId: number, invoiceId: number, attachmentId: number): Promise<Blob> {
		return this.blob(await this.send('GET', routes.attachment(accountId, invoiceId, attachmentId)));
	}

	deleteAttachment(accountId: number, invoiceId: number, attachmentId: number): Promise<void> {
		return this.remove(routes.attachment(accountId, invoiceId, attachmentId));
	}

	async setAttachmentSendByEmail(accountId: number, invoiceId: number, attachmentId: number, value: boolean): Promise<Attachment> {
		const body = { send_by_email: value };
		return dto.toAttachment(await this.write<dto.AttachmentDto>('PUT', routes.attachmentSendByEmail(accountId, invoiceId, attachmentId), body));
	}

	async listBankAccounts(accountId: number): Promise<BankAccount[]> {
		return (await this.get<bank.BankAccountDto[]>(routes.account(accountId, routes.BANK_ACCOUNTS))).map(bank.toBankAccount);
	}

	async createBankAccount(accountId: number, bankAccount: BankAccount): Promise<BankAccount> {
		const path = routes.account(accountId, routes.BANK_ACCOUNTS);
		return bank.toBankAccount(await this.write<bank.BankAccountDto>('POST', path, bank.fromBankAccount(bankAccount)));
	}

	async updateBankAccount(accountId: number, bankAccount: BankAccount): Promise<BankAccount> {
		if (bankAccount.id === null) throw new AppError({ kind: 'unexpected_response', status: 0 });
		const path = routes.accountItem(accountId, routes.BANK_ACCOUNTS, bankAccount.id);
		return bank.toBankAccount(await this.write<bank.BankAccountDto>('PUT', path, bank.fromBankAccount(bankAccount)));
	}

	deleteBankAccount(accountId: number, bankAccountId: number): Promise<void> {
		return this.remove(routes.accountItem(accountId, routes.BANK_ACCOUNTS, bankAccountId));
	}

	async listStatements(accountId: number, bankAccountId: number): Promise<StatementImport[]> {
		const list = await this.get<bank.StatementImportDto[]>(routes.accountStatements(accountId, bankAccountId));
		return list.map(bank.toStatementImport);
	}

	private statementForm(file: File): FormData {
		const form = new FormData();
		form.append(routes.MULTIPART_FILE_FIELD, file, file.name);
		return form;
	}

	async previewStatement(accountId: number, bankAccountId: number, file: File): Promise<StatementPreview> {
		const response = await this.send('POST', routes.accountStatements(accountId, bankAccountId), {
			query: { dry_run: 'true' },
			form: this.statementForm(file)
		});
		return bank.toStatementPreview(await this.json<bank.StatementPreviewDto>(response));
	}

	async importStatement(accountId: number, bankAccountId: number, file: File): Promise<StatementImport> {
		const response = await this.send('POST', routes.accountStatements(accountId, bankAccountId), {
			form: this.statementForm(file)
		});
		return bank.toStatementImport(await this.json<bank.StatementImportDto>(response));
	}

	async listBankMovements(accountId: number, filter: MovementFilter, signal?: AbortSignal): Promise<BankMovement[]> {
		const path = routes.account(accountId, routes.BANK_MOVEMENTS);
		return (await this.get<bank.BankMovementDto[]>(path, bank.movementQuery(filter), signal)).map(bank.toBankMovement);
	}

	async listBankLinks(accountId: number, invoiceId: number): Promise<BankLinks> {
		return bank.toBankLinks(await this.get<bank.BankLinksDto>(routes.invoiceBankLinks(accountId, invoiceId)));
	}

	async linkBankMovement(accountId: number, invoiceId: number, request: LinkRequest): Promise<BankLinks> {
		const path = routes.invoiceBankLinks(accountId, invoiceId);
		return bank.toBankLinks(await this.write<bank.BankLinksDto>('POST', path, bank.fromLinkRequest(request)));
	}

	unlinkBankMovement(accountId: number, invoiceId: number, movementId: number): Promise<void> {
		return this.remove(routes.invoiceBankLink(accountId, invoiceId, movementId));
	}

	async getSettings(accountId: number): Promise<AppSettings> {
		return dto.toSettings(await this.get<dto.SettingsDto>(routes.account(accountId, routes.SETTINGS)));
	}

	async putSettings(accountId: number, settings: AppSettings): Promise<AppSettings> {
		const path = routes.account(accountId, routes.SETTINGS);
		return dto.toSettings(await this.write<dto.SettingsDto>('PUT', path, dto.fromSettings(settings)));
	}

	async listMailTemplates(accountId: number): Promise<MailTemplate[]> {
		return dto.toMailTemplateList(await this.get<{ templates: dto.MailTemplateDto[] }>(routes.account(accountId, routes.MAIL_TEMPLATES)));
	}

	async createMailTemplate(accountId: number, template: MailTemplateDraft): Promise<MailTemplate> {
		return dto.toMailTemplate(await this.write<dto.MailTemplateDto>('POST', routes.account(accountId, routes.MAIL_TEMPLATES), dto.fromMailTemplate(template)));
	}

	async updateMailTemplate(accountId: number, templateId: number, template: MailTemplateDraft): Promise<MailTemplate> {
		return dto.toMailTemplate(await this.write<dto.MailTemplateDto>('PUT', routes.mailTemplate(accountId, templateId), dto.fromMailTemplate(template)));
	}

	deleteMailTemplate(accountId: number, templateId: number): Promise<void> {
		return this.remove(routes.mailTemplate(accountId, templateId));
	}

	async setDefaultMailTemplate(accountId: number, templateId: number): Promise<MailTemplate> {
		return dto.toMailTemplate(await this.write<dto.MailTemplateDto>('PUT', routes.mailTemplateDefault(accountId, templateId), undefined));
	}

	async listMailTemplateVariables(accountId: number): Promise<MailTemplateVariable[]> {
		return dto.toMailTemplateVariables(await this.get<{ variables: dto.MailTemplateVariableDto[] }>(routes.mailTemplateVariables(accountId)));
	}

	async previewMailTemplate(accountId: number, template: Pick<MailTemplateDraft, 'subject' | 'body'>, invoiceId?: number): Promise<MailTemplatePreview> {
		const body = { subject: template.subject, body: template.body, ...(invoiceId === undefined ? {} : { invoice_id: invoiceId }) };
		return dto.toMailTemplatePreview(await this.write<dto.MailTemplatePreviewDto>('POST', routes.mailTemplatePreview(accountId), body));
	}

	async listMailSenders(accountId: number): Promise<MailSenderList> {
		return dto.toMailSenderList(await this.get<dto.MailSenderListDto>(routes.account(accountId, routes.MAIL_SENDERS)));
	}

	/** A Microsoft draft creates a not-yet-connected sender (`auth_method` only travels on creation). */
	async createMailSender(accountId: number, sender: MailSenderDraft, password: string): Promise<MailSender> {
		const body = { ...dto.fromMailSender(sender, password), ...(sender.authMethod === 'microsoft' ? { auth_method: 'microsoft' } : {}) };
		return dto.toMailSender(await this.write<dto.MailSenderDto>('POST', routes.account(accountId, routes.MAIL_SENDERS), body));
	}

	async updateMailSender(accountId: number, senderId: number, sender: MailSenderDraft, password: string): Promise<MailSender> {
		const path = routes.mailSender(accountId, senderId);
		return dto.toMailSender(await this.write<dto.MailSenderDto>('PUT', path, dto.fromMailSender(sender, password)));
	}

	deleteMailSender(accountId: number, senderId: number): Promise<void> {
		return this.remove(routes.mailSender(accountId, senderId));
	}

	async setDefaultMailSender(accountId: number, senderId: number): Promise<MailSender> {
		return dto.toMailSender(await this.write<dto.MailSenderDto>('PUT', routes.mailSenderDefault(accountId, senderId), undefined));
	}

	async connectMicrosoftSender(accountId: number, senderId: number): Promise<MicrosoftConnectSession> {
		const path = `${routes.mailSenderMicrosoft(accountId, senderId)}/connect`;
		return dto.toMicrosoftConnect(await this.write<dto.MicrosoftConnectDto>('POST', path, {}));
	}

	async pollMicrosoftSender(accountId: number, senderId: number, sessionId: string): Promise<MicrosoftPollResult> {
		const path = `${routes.mailSenderMicrosoft(accountId, senderId)}/poll`;
		return dto.toMicrosoftPoll(await this.write<dto.MicrosoftPollDto>('POST', path, { session_id: sessionId }));
	}

	disconnectMicrosoftSender(accountId: number, senderId: number): Promise<void> {
		return this.remove(routes.mailSenderMicrosoft(accountId, senderId));
	}

	async sendMailSenderTest(accountId: number, senderId: number, request: SmtpTestRequest = {}): Promise<void> {
		await this.send('POST', routes.mailSenderTest(accountId, senderId), { body: smtpTestBody(request) });
	}

	async listTaxUnits(): Promise<TaxUnit[]> {
		return (await this.get<taxUnits.TaxUnitDto[]>(routes.TAX_UNITS)).map(taxUnits.toTaxUnit);
	}

	async taxUnitOn(date: string): Promise<TaxUnit> {
		return taxUnits.toTaxUnit(await this.get<taxUnits.TaxUnitDto>(routes.taxUnitOn(date)));
	}

	async createTaxUnit(draft: NewTaxUnit): Promise<TaxUnit> {
		return taxUnits.toTaxUnit(await this.write<taxUnits.TaxUnitDto>('POST', routes.TAX_UNITS, taxUnits.fromNewTaxUnit(draft)));
	}

	deleteTaxUnit(taxUnitId: number): Promise<void> {
		return this.remove(routes.taxUnitItem(taxUnitId));
	}

	async listRecurring(accountId: number, clientId?: number): Promise<RecurringInvoice[]> {
		const query = clientId === undefined ? undefined : { client_id: String(clientId) };
		const list = await this.get<recurring.RecurringDto[]>(routes.account(accountId, routes.RECURRING_INVOICES), query);
		return list.map(recurring.toRecurring);
	}

	async createRecurring(accountId: number, item: RecurringInvoice): Promise<RecurringInvoice> {
		const path = routes.account(accountId, routes.RECURRING_INVOICES);
		return recurring.toRecurring(await this.write<recurring.RecurringDto>('POST', path, recurring.fromRecurring(item)));
	}

	async updateRecurring(accountId: number, item: RecurringInvoice): Promise<RecurringInvoice> {
		if (item.id === null) throw new AppError({ kind: 'unexpected_response', status: 0 });
		const path = routes.recurringItem(accountId, item.id);
		return recurring.toRecurring(await this.write<recurring.RecurringDto>('PUT', path, recurring.fromRecurring(item)));
	}

	deleteRecurring(accountId: number, id: number): Promise<void> {
		return this.remove(routes.recurringItem(accountId, id));
	}

	async setRecurringActive(accountId: number, id: number, active: boolean): Promise<RecurringInvoice> {
		return recurring.toRecurring(await this.write<recurring.RecurringDto>('PUT', routes.recurringActive(accountId, id), { active }));
	}

	async setRecurringAutoSend(accountId: number, id: number, autoSend: boolean): Promise<RecurringInvoice> {
		const path = routes.recurringAutoSend(accountId, id);
		return recurring.toRecurring(await this.write<recurring.RecurringDto>('PUT', path, { auto_send: autoSend }));
	}

	async listRecurringRuns(accountId: number, id: number): Promise<RecurringRun[]> {
		return (await this.get<recurring.RecurringRunDto[]>(routes.recurringRuns(accountId, id))).map(recurring.toRun);
	}

	async generateRecurring(accountId: number, id: number): Promise<GenerateResult> {
		const response = await this.send('POST', routes.recurringGenerate(accountId, id));
		return recurring.toGenerateResult(await this.json<recurring.GenerateDto>(response));
	}

	async getBackupSettings(): Promise<BackupSettings> {
		return dto.toBackupSettings(await this.get<dto.BackupSettingsDto>(routes.ADMIN_BACKUP_SETTINGS));
	}

	async putBackupSettings(settings: BackupSettings): Promise<BackupSettings> {
		const body = dto.fromBackupSettings(settings);
		return dto.toBackupSettings(await this.write<dto.BackupSettingsDto>('PUT', routes.ADMIN_BACKUP_SETTINGS, body));
	}

	async listBackups(): Promise<Backup[]> {
		return (await this.get<dto.BackupDto[]>(routes.ADMIN_BACKUPS)).map(dto.toBackup);
	}

	async requestBackup(): Promise<Backup> {
		return dto.toBackup(await this.json<dto.BackupDto>(await this.send('POST', routes.ADMIN_BACKUPS)));
	}

	async downloadBackup(backupId: number): Promise<Blob> {
		return this.blob(await this.send('GET', routes.backupDownload(backupId)));
	}

	deleteBackup(backupId: number): Promise<void> {
		return this.remove(routes.backupItem(backupId));
	}

	async getBankSyncSettings(): Promise<BankSyncSettings> {
		return bankSync.toBankSyncSettings(await this.get<bankSync.BankSyncSettingsDto>(routes.ADMIN_BANK_SYNC_SETTINGS));
	}

	async putBankSyncSettings(settings: BankSyncSettings): Promise<BankSyncSettings> {
		const body = bankSync.fromBankSyncSettings(settings);
		return bankSync.toBankSyncSettings(await this.write<bankSync.BankSyncSettingsDto>('PUT', routes.ADMIN_BANK_SYNC_SETTINGS, body));
	}

	async triggerBankSyncCycle(): Promise<BankSyncCycle> {
		return bankSync.toCycle(await this.json<bankSync.CycleDto>(await this.send('POST', routes.ADMIN_BANK_SYNC_CYCLES)));
	}

	async listBankSyncCycles(limit: number, offset: number): Promise<Paged<BankSyncCycle>> {
		const page = await this.get<bankSync.PagedDto<bankSync.CycleDto>>(routes.ADMIN_BANK_SYNC_CYCLES, { limit: String(limit), offset: String(offset) });
		return bankSync.toPaged(page, bankSync.toCycle);
	}

	async activeBankSyncCycle(): Promise<BankSyncCycle | null> {
		const active = await this.get<bankSync.CycleDto | null>(routes.ADMIN_BANK_SYNC_ACTIVE);
		return active ? bankSync.toCycle(active) : null;
	}

	async getBankSyncCycle(cycleId: string): Promise<BankSyncCycleDetail> {
		return bankSync.toCycleDetail(await this.get<{ cycle: bankSync.CycleDto; runs?: bankSync.CycleRunDto[] }>(routes.bankSyncCycle(cycleId)));
	}

	async listBankSyncConfigs(accountId: number): Promise<BankSyncConfigSummary[]> {
		return (await this.get<bankSync.ConfigSummaryDto[]>(routes.bankSyncConfigs(accountId))).map(bankSync.toConfigSummary);
	}

	async getBankSyncOffer(accountId: number, bankAccountId: number): Promise<BankSyncOffer> {
		return bankSync.toOffer(await this.get<bankSync.OfferDto>(routes.bankSyncOffer(accountId, bankAccountId)));
	}

	async getBankSyncConfig(accountId: number, bankAccountId: number): Promise<BankSyncConfig | null> {
		const config = await this.get<bankSync.ConfigDto | null>(routes.bankSyncConfig(accountId, bankAccountId));
		return config ? bankSync.toConfig(config) : null;
	}

	async putBankSyncConfig(accountId: number, bankAccountId: number, payload: BankSyncSavePayload): Promise<BankSyncConfig> {
		const body = bankSync.fromConfigPayload(payload);
		return bankSync.toConfig(await this.write<bankSync.ConfigDto>('PUT', routes.bankSyncConfig(accountId, bankAccountId), body));
	}

	async enableBankSync(accountId: number, bankAccountId: number): Promise<BankSyncConfig> {
		return bankSync.toConfig(await this.json<bankSync.ConfigDto>(await this.send('POST', routes.bankSyncEnable(accountId, bankAccountId))));
	}

	async disableBankSync(accountId: number, bankAccountId: number): Promise<BankSyncConfig> {
		return bankSync.toConfig(await this.json<bankSync.ConfigDto>(await this.send('POST', routes.bankSyncDisable(accountId, bankAccountId))));
	}

	async listBankSyncRuns(accountId: number, bankAccountId: number, limit: number, offset: number): Promise<Paged<BankSyncRun>> {
		const page = await this.get<bankSync.PagedDto<bankSync.RunDto>>(routes.bankSyncRuns(accountId, bankAccountId), { limit: String(limit), offset: String(offset) });
		return bankSync.toPaged(page, bankSync.toRun);
	}

	async listPockets(accountId: number): Promise<Pocket[]> {
		return (await this.get<pockets.PocketDto[]>(routes.account(accountId, routes.POCKETS))).map(pockets.toPocket);
	}

	async getPocket(accountId: number, pocketId: number): Promise<Pocket> {
		return pockets.toPocket(await this.get<pockets.PocketDto>(routes.pocket(accountId, pocketId)));
	}

	async createPocket(accountId: number, draft: PocketDraft): Promise<Pocket> {
		return pockets.toPocket(await this.write<pockets.PocketDto>('POST', routes.account(accountId, routes.POCKETS), pockets.fromPocketDraft(draft)));
	}

	async updatePocket(accountId: number, pocketId: number, draft: PocketDraft): Promise<Pocket> {
		return pockets.toPocket(await this.write<pockets.PocketDto>('PUT', routes.pocket(accountId, pocketId), pockets.fromPocketDraft(draft)));
	}

	deletePocket(accountId: number, pocketId: number): Promise<void> {
		return this.remove(routes.pocket(accountId, pocketId));
	}

	async listPocketMovements(accountId: number, pocketId: number, limit: number, offset: number): Promise<PocketMovement[]> {
		const query = { limit: String(limit), offset: String(offset) };
		return (await this.get<pockets.PocketMovementDto[]>(routes.pocketMovements(accountId, pocketId), query)).map(pockets.toPocketMovement);
	}

	async createPocketMovement(accountId: number, pocketId: number, draft: PocketMovementDraft, confirmMismatch: boolean): Promise<PocketMovement> {
		const body = pockets.fromPocketMovementDraft(draft, confirmMismatch);
		return pockets.toPocketMovement(await this.write<pockets.PocketMovementDto>('POST', routes.pocketMovements(accountId, pocketId), body));
	}

	async updatePocketMovement(accountId: number, pocketId: number, movementId: number, draft: PocketMovementDraft, confirmMismatch: boolean): Promise<PocketMovement> {
		const body = pockets.fromPocketMovementDraft(draft, confirmMismatch);
		return pockets.toPocketMovement(await this.write<pockets.PocketMovementDto>('PUT', routes.pocketMovement(accountId, pocketId, movementId), body));
	}

	deletePocketMovement(accountId: number, pocketId: number, movementId: number): Promise<void> {
		return this.remove(routes.pocketMovement(accountId, pocketId, movementId));
	}

	async listPocketAttachments(accountId: number, pocketId: number, movementId: number): Promise<PocketAttachment[]> {
		const list = await this.get<pockets.PocketAttachmentDto[]>(routes.pocketAttachments(accountId, pocketId, movementId));
		return list.map(pockets.toPocketAttachment);
	}

	async uploadPocketAttachments(accountId: number, pocketId: number, movementId: number, files: File[]): Promise<PocketAttachment[]> {
		const form = new FormData();
		for (const file of files) form.append(routes.MULTIPART_FILE_FIELD, file, file.name);
		const response = await this.send('POST', routes.pocketAttachments(accountId, pocketId, movementId), { form });
		return (await this.json<pockets.PocketAttachmentDto[]>(response)).map(pockets.toPocketAttachment);
	}

	async downloadPocketAttachment(accountId: number, pocketId: number, movementId: number, attachmentId: number): Promise<Blob> {
		return this.blob(await this.send('GET', routes.pocketAttachment(accountId, pocketId, movementId, attachmentId)));
	}

	deletePocketAttachment(accountId: number, pocketId: number, movementId: number, attachmentId: number): Promise<void> {
		return this.remove(routes.pocketAttachment(accountId, pocketId, movementId, attachmentId));
	}
}
