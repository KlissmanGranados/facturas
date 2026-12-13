import {
	accountId,
	billableItems,
	DEFAULT_INVOICE_DIRECTION,
	isWritable,
	localTimestamp,
	RATE_UNAVAILABLE,
	needsExchangeRate,
	type AccountAccess,
	type AppSettings,
	type Attachment,
	type Backup,
	type BackupSettings,
	type Client,
	type Export,
	type Grant,
	type GrantLevel,
	type SetupDraft,
	type SystemMail,
	type SystemMailDraft,
	type SystemMailSecret,
	type Invoice,
	type InvoiceDirection,
	type InvoicePage,
	type InvoicePageRequest,
	type InvoiceSummary,
	type InvoiceItem,
	type InvoiceStatus,
	type RateSuggestion,
	type NewUser,
	type Tax,
	type Withholding,
	type User
} from '#lib/domain';
import { AppError, toAppError } from './errors';
import type {
	AccountPort,
	AttachmentPort,
	BackupPort,
	ClientPort,
	DocumentPort,
	ExchangeRatePort,
	ExportPort,
	InvoiceExportOptions,
	MovementExportSelection,
	InvoicePort,
	SettingsPort,
	SetupPort,
	SystemMailPort,
	TaxPort,
	WithholdingPort,
	UserPort
} from './ports';

function ensureWritable(account: AccountAccess): void {
	if (!isWritable(account)) throw new AppError({ kind: 'read_only' });
}

export class ClientService {
	constructor(private readonly port: ClientPort) {}

	all(account: AccountAccess): Promise<Client[]> {
		return this.port.listClients(accountId(account));
	}

	save(account: AccountAccess, client: Client): Promise<Client> {
		ensureWritable(account);
		return client.id === null
			? this.port.createClient(accountId(account), client)
			: this.port.updateClient(accountId(account), client);
	}

	async delete(account: AccountAccess, clientId: number): Promise<void> {
		ensureWritable(account);
		await this.port.deleteClient(accountId(account), clientId);
	}
}

export class WithholdingService {
	constructor(private readonly port: WithholdingPort) {}

	all(account: AccountAccess): Promise<Withholding[]> {
		return this.port.listWithholdings(accountId(account));
	}

	save(account: AccountAccess, withholding: Withholding): Promise<Withholding> {
		ensureWritable(account);
		return withholding.id === null
			? this.port.createWithholding(accountId(account), withholding)
			: this.port.updateWithholding(accountId(account), withholding);
	}

	async delete(account: AccountAccess, withholdingId: number): Promise<void> {
		ensureWritable(account);
		await this.port.deleteWithholding(accountId(account), withholdingId);
	}
}

export class TaxService {
	constructor(private readonly port: TaxPort) {}

	all(account: AccountAccess): Promise<Tax[]> {
		return this.port.listTaxes(accountId(account));
	}

	save(account: AccountAccess, tax: Tax): Promise<Tax> {
		ensureWritable(account);
		return tax.id === null
			? this.port.createTax(accountId(account), tax)
			: this.port.updateTax(accountId(account), tax);
	}

	async delete(account: AccountAccess, taxId: number): Promise<void> {
		ensureWritable(account);
		await this.port.deleteTax(accountId(account), taxId);
	}
}

export class SettingsService {
	constructor(private readonly port: SettingsPort) {}

	load(account: AccountAccess): Promise<AppSettings> {
		return this.port.getSettings(accountId(account));
	}

	save(account: AccountAccess, settings: AppSettings): Promise<AppSettings> {
		ensureWritable(account);
		return this.port.putSettings(accountId(account), settings);
	}
}

/** Sharing of an account: `accountId` null is the caller's own, otherwise the account they may write to. */
export class AccountService {
	constructor(private readonly port: AccountPort) {}

	grants(accountId: number | null = null): Promise<Grant[]> {
		return this.port.grants(accountId);
	}

	grant(username: string, level: GrantLevel = 'read', accountId: number | null = null): Promise<Grant> {
		return this.port.grant(accountId, username.trim(), level);
	}

	setLevel(readerId: number, level: GrantLevel, accountId: number | null = null): Promise<Grant> {
		return this.port.setGrantLevel(accountId, readerId, level);
	}

	revoke(readerId: number, accountId: number | null = null): Promise<void> {
		return this.port.revoke(accountId, readerId);
	}
}

export class UserService {
	constructor(private readonly port: UserPort) {}

	all(): Promise<User[]> {
		return this.port.listUsers();
	}

	create(user: NewUser): Promise<User> {
		return this.port.createUser(user);
	}

	setDisabled(userId: number, disabled: boolean): Promise<User> {
		return this.port.setUserDisabled(userId, disabled);
	}

	setPassword(userId: number, password: string): Promise<User> {
		return this.port.setUserPassword(userId, password);
	}

	setAdmin(userId: number, granted: boolean): Promise<User> {
		return this.port.setUserAdmin(userId, granted);
	}
}

/** First-run setup of the first administrator. */
export class SetupService {
	constructor(private readonly port: SetupPort) {}

	/** Whether the app still needs its first administrator; an unreachable server is treated as "no". */
	async needed(): Promise<boolean> {
		try {
			return await this.port.setupNeeded();
		} catch {
			return false;
		}
	}

	create(draft: SetupDraft): Promise<User> {
		return this.port.createFirstAdmin(draft);
	}
}

export class SystemMailService {
	constructor(private readonly port: SystemMailPort) {}

	get(): Promise<SystemMail> {
		return this.port.getSystemMail();
	}

	save(draft: SystemMailDraft, secret: SystemMailSecret): Promise<SystemMail> {
		return this.port.saveSystemMail(draft, secret);
	}

	/** Tests the form's current values without saving them. */
	test(to: string, draft: SystemMailDraft, secret: SystemMailSecret): Promise<void> {
		return this.port.sendSystemMailTest(to, { draft, secret });
	}
}

export interface SaveOutcome {
	invoice: Invoice;
	/** Attachment uploads or removals that failed after the invoice was saved. */
	problems: AppError[];
	/** The new files whose upload failed: they were not stored, so they stay pending. */
	failedFiles: File[];
	/** The attachments whose removal failed: they are still stored, so their removal stays pending. */
	failedRemovals: Attachment[];
}

export class InvoiceService {
	constructor(
		private readonly invoices: InvoicePort,
		private readonly attachmentsPort: AttachmentPort,
		private readonly documents: DocumentPort
	) {}

	/** One page of a list with the count, totals and ids of its whole filtered set. */
	page(account: AccountAccess, request: InvoicePageRequest, signal?: AbortSignal): Promise<InvoicePage> {
		return this.invoices.listInvoicePage(accountId(account), request, signal);
	}

	/** The dashboard figures, computed by the server for `today` in `displayCurrency`. */
	summary(account: AccountAccess, displayCurrency: string, today: string, signal?: AbortSignal): Promise<InvoiceSummary> {
		return this.invoices.getInvoiceSummary(accountId(account), displayCurrency, today, signal);
	}

	get(account: AccountAccess, invoiceId: number): Promise<Invoice> {
		return this.invoices.getInvoice(accountId(account), invoiceId);
	}

	nextInvoiceNumber(account: AccountAccess, fiscal = true, direction: InvoiceDirection = 'issued'): Promise<string> {
		return this.invoices.nextInvoiceNumber(accountId(account), fiscal, direction);
	}

	async delete(account: AccountAccess, invoiceId: number): Promise<void> {
		ensureWritable(account);
		await this.invoices.deleteInvoice(accountId(account), invoiceId);
	}

	attachments(account: AccountAccess, invoiceId: number): Promise<Attachment[]> {
		return this.attachmentsPort.listAttachments(accountId(account), invoiceId);
	}

	async setAttachmentSendByEmail(account: AccountAccess, attachment: Attachment, value: boolean): Promise<Attachment> {
		ensureWritable(account);
		return this.attachmentsPort.setAttachmentSendByEmail(accountId(account), attachment.invoiceId, attachment.id, value);
	}

	/**
	 * Saves the invoice (only lines with a description), then uploads the new
	 * files and removes the dropped attachments; their failures are reported
	 * as problems because the invoice itself was already saved.
	 */
	async save(
		account: AccountAccess,
		invoice: Invoice,
		items: InvoiceItem[],
		newFiles: File[],
		removed: Attachment[]
	): Promise<SaveOutcome> {
		ensureWritable(account);
		const document: Invoice = { ...invoice, items: billableItems(items) };
		if (!needsExchangeRate(document)) {
			document.exchangeRate = 1;
			document.exchangeRateSource = null;
		}
		const id = accountId(account);
		const saved =
			document.id !== null
				? await this.invoices.updateInvoice(id, document)
				: await this.invoices.createInvoice(id, document);
		if (saved.id === null) throw new AppError({ kind: 'unexpected_response', status: 0 });
		const problems: AppError[] = [];
		const failedFiles: File[] = [];
		const failedRemovals: Attachment[] = [];
		if (newFiles.length > 0) {
			try {
				await this.attachmentsPort.uploadAttachments(id, saved.id, newFiles);
			} catch (error) {
				problems.push(toAppError(error));
				// One request carries every file: a failure leaves none of them stored.
				failedFiles.push(...newFiles);
			}
		}
		for (const attachment of removed) {
			try {
				await this.attachmentsPort.deleteAttachment(id, saved.id, attachment.id);
			} catch (error) {
				problems.push(toAppError(error));
				failedRemovals.push(attachment);
			}
		}
		return { invoice: saved, problems, failedFiles, failedRemovals };
	}

	/** Downloads the server-rendered PDF; read-only accounts can download too. */
	async savePdf(account: AccountAccess, invoiceId: number, fileName: string): Promise<void> {
		const pdf = await this.invoices.downloadInvoicePdf(accountId(account), invoiceId);
		this.documents.saveFile(fileName, pdf);
	}

	/** Changes the payment status. Owner only. */
	setStatus(account: AccountAccess, invoiceId: number, status: InvoiceStatus): Promise<Invoice> {
		ensureWritable(account);
		return this.invoices.updateInvoiceStatus(accountId(account), invoiceId, status);
	}

	/** Emails the invoice to the client's billing address. Owner only. */
	sendEmail(account: AccountAccess, invoiceId: number, senderId?: number, mailTemplateId?: number, confirmResend?: boolean): Promise<Invoice> {
		ensureWritable(account);
		if (confirmResend === true) return this.invoices.sendInvoiceEmail(accountId(account), invoiceId, senderId, mailTemplateId, true);
		return this.invoices.sendInvoiceEmail(accountId(account), invoiceId, senderId, mailTemplateId);
	}

	async openAttachment(account: AccountAccess, attachment: Attachment): Promise<void> {
		const data = await this.attachmentsPort.downloadAttachment(accountId(account), attachment.invoiceId, attachment.id);
		this.documents.openFile(attachment.fileName, data);
	}
}

/** Looks up an automatic rate; it never throws, so the editor flow cannot break. */
export class ExchangeRateService {
	constructor(private readonly port: ExchangeRatePort) {}

	async suggest(rateCurrencyCode: string, currencyCode: string): Promise<RateSuggestion> {
		try {
			return await this.port.suggestExchangeRate(rateCurrencyCode, currencyCode);
		} catch {
			return RATE_UNAVAILABLE;
		}
	}
}

/** Queued invoice and movement exports; each user manages their own jobs. */
export class ExportService {
	constructor(
		private readonly exports: ExportPort,
		private readonly documents: DocumentPort
	) {}

	/** Queues the selected invoices, named after the local time `at` when the export is a ZIP. */
	request(
		account: AccountAccess,
		invoiceIds: number[],
		at: Date,
		direction: InvoiceDirection = DEFAULT_INVOICE_DIRECTION,
		options?: InvoiceExportOptions
	): Promise<Export> {
		if (invoiceIds.length === 0) return Promise.reject(new AppError({ kind: 'nothing_selected' }));
		return options === undefined
			? this.exports.requestExport(accountId(account), invoiceIds, localTimestamp(at), direction)
			: this.exports.requestExport(accountId(account), invoiceIds, localTimestamp(at), direction, options);
	}

	requestMovements(account: AccountAccess, selection: MovementExportSelection, fileName: string): Promise<Export> {
		return this.exports.requestMovementExport(accountId(account), selection, fileName);
	}

	all(account: AccountAccess): Promise<Export[]> {
		return this.exports.listExports(accountId(account));
	}

	get(account: AccountAccess, exportId: number): Promise<Export> {
		return this.exports.getExport(accountId(account), exportId);
	}

	/** Downloads a finished export; nothing is saved when it fails. */
	async save(account: AccountAccess, item: Export): Promise<void> {
		const zip = await this.exports.downloadExport(accountId(account), item.id);
		this.documents.saveFile(item.fileName, zip);
	}

	delete(account: AccountAccess, exportId: number): Promise<void> {
		return this.exports.deleteExport(accountId(account), exportId);
	}
}

/** Server backups: schedule, history, manual runs, download and delete. Administrators only (the server enforces it). */
export class BackupService {
	constructor(
		private readonly port: BackupPort,
		private readonly documents: DocumentPort
	) {}

	settings(): Promise<BackupSettings> {
		return this.port.getBackupSettings();
	}

	saveSettings(settings: BackupSettings): Promise<BackupSettings> {
		return this.port.putBackupSettings(settings);
	}

	all(): Promise<Backup[]> {
		return this.port.listBackups();
	}

	request(): Promise<Backup> {
		return this.port.requestBackup();
	}

	/** Downloads the archive of a succeeded backup; nothing is saved when it fails. */
	async save(item: Backup): Promise<void> {
		const archive = await this.port.downloadBackup(item.id);
		this.documents.saveFile(item.fileName ?? `backup-${item.id}.tar.gz`, archive);
	}

	delete(backupId: number): Promise<void> {
		return this.port.deleteBackup(backupId);
	}
}
