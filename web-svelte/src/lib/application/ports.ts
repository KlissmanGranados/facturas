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
	BankAccount,
	BankLinks,
	BankMovement,
	Client,
	Export,
	Grant,
	GrantLevel,
	SystemMail,
	SystemMailDraft,
	SystemMailSecret,
	SetupDraft,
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
	TaxUnit,
	NewTaxUnit,
	Passkey,
	Withholding,
	User,
	RateSuggestion,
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
	RecurringRun,
	GenerateResult
} from '#lib/domain';

export interface LoginResult {
	token: string;
	expiresAt: string;
	user: User;
}

/** A renewed token and when it expires. */
export interface SessionGrant {
	token: string;
	expiresAt: string;
}

/** Login answer of an account with 2FA: a second step is needed before a session exists. */
export interface MfaChallenge {
	mfaRequired: true;
	mfaToken: string;
	mfaExpiresAt: string;
}

/** A completed login; `mfaReset` is true when email recovery just switched 2FA off. */
export interface MfaLoginResult extends LoginResult {
	mfaReset: boolean;
}

/** Where the recovery code was sent (masked) and until when it is valid. */
export interface MfaEmailSent {
	emailHint: string;
	expiresAt: string;
}

/** Material to register the authenticator app. */
export interface MfaSetup {
	secret: string;
	otpauthUrl: string;
	qrPngBase64: string;
}

/** WebAuthn creation or request options as the server sends them (`{publicKey}` with base64url fields). */
export interface PasskeyOptions {
	publicKey: Record<string, unknown>;
}

/** A server-issued, single-use WebAuthn challenge. */
export interface PasskeyChallenge {
	challengeId: string;
	options: PasskeyOptions;
}

/** `PublicKeyCredential.toJSON()` of a registration or an assertion, ready to send to the server. */
export type PasskeyCredentialJson = Record<string, unknown>;

export type PasskeyMediation = 'conditional' | 'optional' | 'required' | 'silent';

/** The browser's WebAuthn API. Cancelling a prompt rejects with a `cancelled` AppError. */
export interface PasskeyAuthenticator {
	/** True when the browser exposes WebAuthn. */
	isSupported(): boolean;
	/** True when the device has a built-in authenticator (biometrics / screen lock). */
	platformAvailable(): Promise<boolean>;
	/** True when passkeys can be offered in the username field's autofill. */
	conditionalAvailable(): Promise<boolean>;
	create(options: PasskeyOptions): Promise<PasskeyCredentialJson>;
	get(options: PasskeyOptions, mediation?: PasskeyMediation, signal?: AbortSignal): Promise<PasskeyCredentialJson>;
	/** Tells the browser a credential no longer exists on the server so it stops offering it (best effort). */
	signalUnknown(credentialId: string, rpId?: string): Promise<void>;
}

/** Passkey sign-in (public) and management (signed-in user) endpoints. */
export interface PasskeyPort {
	passkeyLoginStart(): Promise<PasskeyChallenge>;
	passkeyLoginFinish(challengeId: string, credential: PasskeyCredentialJson): Promise<LoginResult>;
	listPasskeys(): Promise<Passkey[]>;
	/** Starts a registration; the current password is re-checked. */
	passkeyRegisterStart(password: string): Promise<PasskeyChallenge>;
	passkeyRegisterFinish(challengeId: string, name: string, credential: PasskeyCredentialJson): Promise<Passkey>;
	deletePasskey(id: string): Promise<void>;
}

export interface ConnectionPort {
	setToken(token: string | null): void;
	setLocale(locale: Locale): void;
}

export interface AuthPort {
	login(username: string, password: string): Promise<LoginResult | MfaChallenge>;
	/** Second login step: the authenticator code. */
	loginMfa(mfaToken: string, code: string): Promise<MfaLoginResult>;
	/** Emails the recovery code of a pending 2FA login. */
	sendMfaEmail(mfaToken: string): Promise<MfaEmailSent>;
	/** Logs in with the emailed code; the server disables 2FA. */
	recoverMfa(mfaToken: string, code: string): Promise<MfaLoginResult>;
	/** Renews the token (requires a not yet expired one). */
	refresh(): Promise<SessionGrant>;
	/** Revokes the session on the server. */
	logout(): Promise<void>;
	/** The signed-in user of the current token. */
	me(): Promise<User>;
	/** Changes the own password; answers the user with `mustChangePassword` cleared. */
	changePassword(currentPassword: string, newPassword: string): Promise<User>;
}

/** First-run setup: runs before any session exists. */
export interface SetupPort {
	/** True while no administrator exists. */
	setupNeeded(): Promise<boolean>;
	/** Creates the first (pure) administrator; no session is started. */
	createFirstAdmin(draft: SetupDraft): Promise<User>;
}

/** Email and two-step verification of the signed-in user; every call answers the updated user. */
export interface SecurityPort {
	setEmail(email: string): Promise<User>;
	verifyEmail(code: string): Promise<User>;
	mfaSetup(): Promise<MfaSetup>;
	mfaEnable(password: string, code: string): Promise<User>;
	/** Emails a one-time code required to turn 2FA off. */
	mfaDisableEmail(): Promise<MfaEmailSent>;
	mfaDisable(password: string, emailCode: string): Promise<User>;
}

export interface UserPort {
	listUsers(): Promise<User[]>;
	createUser(user: NewUser): Promise<User>;
	/** Deactivates or reactivates a user; deactivating revokes their sessions. */
	setUserDisabled(userId: number, disabled: boolean): Promise<User>;
	/** Sets a new password: the user must change it at the next sign-in. */
	setUserPassword(userId: number, password: string): Promise<User>;
	/** Grants or revokes administration rights on a regular user. */
	setUserAdmin(userId: number, granted: boolean): Promise<User>;
}

/** Outgoing mail of the whole system (administrators only). */
export interface SystemMailPort {
	getSystemMail(): Promise<SystemMail>;
	saveSystemMail(draft: SystemMailDraft, secret: SystemMailSecret): Promise<SystemMail>;
	/** Sends a test message; with `settings` it tries those values without saving them. */
	sendSystemMailTest(to: string, settings?: { draft: SystemMailDraft; secret: SystemMailSecret }): Promise<void>;
}

/** Grants of one account: `accountId` null is the caller's own (`/me/grants`), otherwise an account they may write to. */
export interface AccountPort {
	accounts(): Promise<AccountAccess[]>;
	grants(accountId: number | null): Promise<Grant[]>;
	grant(accountId: number | null, username: string, level: GrantLevel): Promise<Grant>;
	setGrantLevel(accountId: number | null, readerId: number, level: GrantLevel): Promise<Grant>;
	revoke(accountId: number | null, readerId: number): Promise<void>;
}

export interface ClientPort {
	listClients(accountId: number): Promise<Client[]>;
	createClient(accountId: number, client: Client): Promise<Client>;
	updateClient(accountId: number, client: Client): Promise<Client>;
	deleteClient(accountId: number, clientId: number): Promise<void>;
}

export interface TaxPort {
	listTaxes(accountId: number): Promise<Tax[]>;
	createTax(accountId: number, tax: Tax): Promise<Tax>;
	updateTax(accountId: number, tax: Tax): Promise<Tax>;
	deleteTax(accountId: number, taxId: number): Promise<void>;
}

export interface WithholdingPort {
	listWithholdings(accountId: number): Promise<Withholding[]>;
	createWithholding(accountId: number, withholding: Withholding): Promise<Withholding>;
	updateWithholding(accountId: number, withholding: Withholding): Promise<Withholding>;
	deleteWithholding(accountId: number, withholdingId: number): Promise<void>;
}

export interface InvoicePort {
	/** One page of the list with the count, totals and ids of the whole filtered set. An aborted `signal` rejects with a `cancelled` AppError. */
	listInvoicePage(accountId: number, request: InvoicePageRequest, signal?: AbortSignal): Promise<InvoicePage>;
	/** The dashboard figures for `today` (`YYYY-MM-DD`, the caller's date) in `displayCurrency`. */
	getInvoiceSummary(accountId: number, displayCurrency: string, today: string, signal?: AbortSignal): Promise<InvoiceSummary>;
	getInvoice(accountId: number, invoiceId: number): Promise<Invoice>;
	/** Read-only preview of the next number of an issued note's sequence; received numbers are typed by the user. */
	nextInvoiceNumber(accountId: number, fiscal?: boolean, direction?: InvoiceDirection): Promise<string>;
	createInvoice(accountId: number, invoice: Invoice): Promise<Invoice>;
	updateInvoice(accountId: number, invoice: Invoice): Promise<Invoice>;
	deleteInvoice(accountId: number, invoiceId: number): Promise<void>;
	/** The invoice rendered by the server as a PDF file. */
	downloadInvoicePdf(accountId: number, invoiceId: number): Promise<Blob>;
	updateInvoiceStatus(accountId: number, invoiceId: number, status: InvoiceStatus): Promise<Invoice>;
	/**
	 * Emails the invoice PDF to the client's billing address (the server allows one manual send). `confirmResend` is true only
	 * when the user confirmed sending again an invoice whose earlier attempt is unconfirmed.
	 */
	sendInvoiceEmail(accountId: number, invoiceId: number, senderId?: number, mailTemplateId?: number, confirmResend?: boolean): Promise<Invoice>;
}

/** Suggested exchange rates; a failure is an unavailable suggestion, never an error. */
export interface ExchangeRatePort {
	/** Units of `currencyCode` per 1 `rateCurrencyCode`. */
	suggestExchangeRate(rateCurrencyCode: string, currencyCode: string): Promise<RateSuggestion>;
}

export type InvoiceExportKind = 'invoice_zip' | 'invoice_csv' | 'invoice_pdf';

export type InvoiceExportOptions =
	| { kind?: 'invoice_zip'; fileName?: never }
	| { kind: 'invoice_csv' | 'invoice_pdf'; fileName?: string };

export type MovementExportSelection = { movementIds: number[]; filter?: never } | { filter: MovementFilter; movementIds?: never };

/** Queued exports; each one belongs to the user who asked for it. */
export interface ExportPort {
	requestExport(
		accountId: number,
		invoiceIds: number[],
		localTimestamp: string,
		direction?: InvoiceDirection,
		options?: InvoiceExportOptions
	): Promise<Export>;
	requestMovementExport(accountId: number, selection: MovementExportSelection, fileName: string): Promise<Export>;
	listExports(accountId: number): Promise<Export[]>;
	getExport(accountId: number, exportId: number): Promise<Export>;
	downloadExport(accountId: number, exportId: number): Promise<Blob>;
	/** Removes the export and its file; a processing export is cancelled. */
	deleteExport(accountId: number, exportId: number): Promise<void>;
}

/** Server backups; administrators only. */
export interface BackupPort {
	getBackupSettings(): Promise<BackupSettings>;
	putBackupSettings(settings: BackupSettings): Promise<BackupSettings>;
	/** Newest first. */
	listBackups(): Promise<Backup[]>;
	/** Queues a manual backup (fails when one is already pending or running). */
	requestBackup(): Promise<Backup>;
	downloadBackup(backupId: number): Promise<Blob>;
	deleteBackup(backupId: number): Promise<void>;
}

/** The global Unidad Tributaria registry: readable by anyone signed in, written by administrators only. */
export interface TaxUnitPort {
	/** Newest `valid_from` first. */
	listTaxUnits(): Promise<TaxUnit[]>;
	/** Rejected with 422 `tax_unit.unavailable` when the date is before the first entry. */
	taxUnitOn(date: string): Promise<TaxUnit>;
	/** Rejected with 403 `access.admin_required`, 409 `tax_unit.date_duplicated`, 422 `tax_unit.value_invalid` / `tax_unit.gazette_too_long`. */
	createTaxUnit(draft: NewTaxUnit): Promise<TaxUnit>;
	deleteTaxUnit(taxUnitId: number): Promise<void>;
}

/** Bank accounts, statement imports, movements and their links to invoices. */
export interface BankPort {
	listBankAccounts(accountId: number): Promise<BankAccount[]>;
	createBankAccount(accountId: number, bankAccount: BankAccount): Promise<BankAccount>;
	updateBankAccount(accountId: number, bankAccount: BankAccount): Promise<BankAccount>;
	deleteBankAccount(accountId: number, bankAccountId: number): Promise<void>;
	/** Newest first, failed attempts included. */
	listStatements(accountId: number, bankAccountId: number): Promise<StatementImport[]>;
	/** Dry run: parses and validates the file, stores nothing. */
	previewStatement(accountId: number, bankAccountId: number, file: File): Promise<StatementPreview>;
	importStatement(accountId: number, bankAccountId: number, file: File): Promise<StatementImport>;
	/** An aborted `signal` rejects with a `cancelled` AppError. */
	listBankMovements(accountId: number, filter: MovementFilter, signal?: AbortSignal): Promise<BankMovement[]>;
	listBankLinks(accountId: number, invoiceId: number): Promise<BankLinks>;
	linkBankMovement(accountId: number, invoiceId: number, request: LinkRequest): Promise<BankLinks>;
	unlinkBankMovement(accountId: number, invoiceId: number, movementId: number): Promise<void>;
}

/** Automatic bank sync: the admin schedule and cycles, and the per-account automation. */
export interface BankSyncPort {
	getBankSyncSettings(): Promise<BankSyncSettings>;
	putBankSyncSettings(settings: BankSyncSettings): Promise<BankSyncSettings>;
	/** Starts a cycle (fails with `bank_sync.already_running` when one is active). */
	triggerBankSyncCycle(): Promise<BankSyncCycle>;
	listBankSyncCycles(limit: number, offset: number): Promise<Paged<BankSyncCycle>>;
	activeBankSyncCycle(): Promise<BankSyncCycle | null>;
	getBankSyncCycle(cycleId: string): Promise<BankSyncCycleDetail>;
	listBankSyncConfigs(accountId: number): Promise<BankSyncConfigSummary[]>;
	/** What the server offers for the bank account; no providers means no automation. */
	getBankSyncOffer(accountId: number, bankAccountId: number): Promise<BankSyncOffer>;
	getBankSyncConfig(accountId: number, bankAccountId: number): Promise<BankSyncConfig | null>;
	putBankSyncConfig(accountId: number, bankAccountId: number, payload: BankSyncSavePayload): Promise<BankSyncConfig>;
	enableBankSync(accountId: number, bankAccountId: number): Promise<BankSyncConfig>;
	disableBankSync(accountId: number, bankAccountId: number): Promise<BankSyncConfig>;
	listBankSyncRuns(accountId: number, bankAccountId: number, limit: number, offset: number): Promise<Paged<BankSyncRun>>;
}

export interface AttachmentPort {
	listAttachments(accountId: number, invoiceId: number): Promise<Attachment[]>;
	uploadAttachments(accountId: number, invoiceId: number, files: File[]): Promise<Attachment[]>;
	downloadAttachment(accountId: number, invoiceId: number, attachmentId: number): Promise<Blob>;
	deleteAttachment(accountId: number, invoiceId: number, attachmentId: number): Promise<void>;
	setAttachmentSendByEmail(accountId: number, invoiceId: number, attachmentId: number, value: boolean): Promise<Attachment>;
}

/** Savings pockets, their movements (optionally backed by a bank movement) and receipts. */
export interface PocketPort {
	listPockets(accountId: number): Promise<Pocket[]>;
	getPocket(accountId: number, pocketId: number): Promise<Pocket>;
	createPocket(accountId: number, draft: PocketDraft): Promise<Pocket>;
	/** Rejected with 409 `pocket.currency_locked` when the currency changes and the pocket has movements. */
	updatePocket(accountId: number, pocketId: number, draft: PocketDraft): Promise<Pocket>;
	/** Rejected with 409 `pocket.in_use` while the pocket has movements. */
	deletePocket(accountId: number, pocketId: number): Promise<void>;
	/** Newest first. */
	listPocketMovements(accountId: number, pocketId: number, limit: number, offset: number): Promise<PocketMovement[]>;
	/** Rejected with 422 `pocket.insufficient_funds` when the balance would go below zero. */
	createPocketMovement(accountId: number, pocketId: number, draft: PocketMovementDraft, confirmMismatch: boolean): Promise<PocketMovement>;
	updatePocketMovement(accountId: number, pocketId: number, movementId: number, draft: PocketMovementDraft, confirmMismatch: boolean): Promise<PocketMovement>;
	deletePocketMovement(accountId: number, pocketId: number, movementId: number): Promise<void>;
	listPocketAttachments(accountId: number, pocketId: number, movementId: number): Promise<PocketAttachment[]>;
	uploadPocketAttachments(accountId: number, pocketId: number, movementId: number, files: File[]): Promise<PocketAttachment[]>;
	downloadPocketAttachment(accountId: number, pocketId: number, movementId: number, attachmentId: number): Promise<Blob>;
	deletePocketAttachment(accountId: number, pocketId: number, movementId: number, attachmentId: number): Promise<void>;
}

export interface SettingsPort {
	getSettings(accountId: number): Promise<AppSettings>;
	putSettings(accountId: number, settings: AppSettings): Promise<AppSettings>;
}

/** Per-account outgoing mail senders. Passwords only go up, never down. */
export interface MailSenderPort {
	listMailSenders(accountId: number): Promise<MailSenderList>;
	/** A Microsoft draft creates a not-yet-connected sender to pair afterwards. */
	createMailSender(accountId: number, sender: MailSenderDraft, password: string): Promise<MailSender>;
	updateMailSender(accountId: number, senderId: number, sender: MailSenderDraft, password: string): Promise<MailSender>;
	/** Rejected with 409 `mail_sender.in_use` while recurring templates use it. */
	deleteMailSender(accountId: number, senderId: number): Promise<void>;
	setDefaultMailSender(accountId: number, senderId: number): Promise<MailSender>;
	/** Sends a test email; blank fields use the server defaults. */
	sendMailSenderTest(accountId: number, senderId: number, request?: SmtpTestRequest): Promise<void>;
	connectMicrosoftSender(accountId: number, senderId: number): Promise<MicrosoftConnectSession>;
	pollMicrosoftSender(accountId: number, senderId: number, sessionId: string): Promise<MicrosoftPollResult>;
	/** Drops the Microsoft tokens and turns the sender off. */
	disconnectMicrosoftSender(accountId: number, senderId: number): Promise<void>;
}

/** Per-client recurring invoice templates, their run history and the manual "generate now". */
export interface RecurringPort {
	listRecurring(accountId: number, clientId?: number): Promise<RecurringInvoice[]>;
	createRecurring(accountId: number, recurring: RecurringInvoice): Promise<RecurringInvoice>;
	updateRecurring(accountId: number, recurring: RecurringInvoice): Promise<RecurringInvoice>;
	deleteRecurring(accountId: number, id: number): Promise<void>;
	setRecurringActive(accountId: number, id: number, active: boolean): Promise<RecurringInvoice>;
	setRecurringAutoSend(accountId: number, id: number, autoSend: boolean): Promise<RecurringInvoice>;
	listRecurringRuns(accountId: number, id: number): Promise<RecurringRun[]>;
	generateRecurring(accountId: number, id: number): Promise<GenerateResult>;
}

/** Hands files to the user (browser downloads, new tabs). */
export interface DocumentPort {
	saveFile(fileName: string, data: Blob): void;
	openFile(fileName: string, data: Blob): void;
}

/** Per-account email templates (subject and body with `{{variables}}`). */
export interface MailTemplatePort {
	/** Default first, then by name. */
	listMailTemplates(accountId: number): Promise<MailTemplate[]>;
	/** Rejected with 422 `mail_template.unknown_variable` for names outside the variables. */
	createMailTemplate(accountId: number, template: MailTemplateDraft): Promise<MailTemplate>;
	updateMailTemplate(accountId: number, templateId: number, template: MailTemplateDraft): Promise<MailTemplate>;
	/** Rejected with 409 `mail_template.in_use` while recurring templates use it. */
	deleteMailTemplate(accountId: number, templateId: number): Promise<void>;
	setDefaultMailTemplate(accountId: number, templateId: number): Promise<MailTemplate>;
	listMailTemplateVariables(accountId: number): Promise<MailTemplateVariable[]>;
	/** Rendered with the invoice's data, or with the example values without `invoiceId`. */
	previewMailTemplate(accountId: number, template: Pick<MailTemplateDraft, 'subject' | 'body'>, invoiceId?: number): Promise<MailTemplatePreview>;
}

export type Api = ConnectionPort &
	AuthPort &
	SetupPort &
	SystemMailPort &
	SecurityPort &
	PasskeyPort &
	UserPort &
	AccountPort &
	ClientPort &
	TaxPort &
	WithholdingPort &
	TaxUnitPort &
	InvoicePort &
	ExchangeRatePort &
	ExportPort &
	BackupPort &
	BankPort &
	BankSyncPort &
	AttachmentPort &
	PocketPort &
	SettingsPort &
	MailSenderPort &
	MailTemplatePort &
	RecurringPort;
