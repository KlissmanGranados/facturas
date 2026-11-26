import {
	accountId,
	candidateFilter,
	CONFIRMABLE_LINK_CODES,
	bankErrorKey,
	isWritable,
	rankCandidates,
	type AccountAccess,
	type BankAccount,
	type BankLinks,
	type BankMovement,
	type InvoiceDirection,
	type LinkRequest,
	MOVEMENT_PAGE_SIZE,
	type MovementFilter,
	type StatementImport,
	type StatementPreview
} from '#lib/domain';
import { AppError, toAppError } from './errors';
import type { BankPort } from './ports';

function ensureWritable(account: AccountAccess): void {
	if (!isWritable(account)) throw new AppError({ kind: 'read_only' });
}

/** Bank accounts, statement imports, movements and the invoice links; writes are owner only. */
export class BankService {
	constructor(private readonly port: BankPort) {}

	accounts(account: AccountAccess): Promise<BankAccount[]> {
		return this.port.listBankAccounts(accountId(account));
	}

	saveAccount(account: AccountAccess, bankAccount: BankAccount): Promise<BankAccount> {
		ensureWritable(account);
		return bankAccount.id === null
			? this.port.createBankAccount(accountId(account), bankAccount)
			: this.port.updateBankAccount(accountId(account), bankAccount);
	}

	async deleteAccount(account: AccountAccess, bankAccountId: number): Promise<void> {
		ensureWritable(account);
		await this.port.deleteBankAccount(accountId(account), bankAccountId);
	}

	statements(account: AccountAccess, bankAccountId: number): Promise<StatementImport[]> {
		return this.port.listStatements(accountId(account), bankAccountId);
	}

	/** Parses and validates the file on the server without storing anything. */
	previewStatement(account: AccountAccess, bankAccountId: number, file: File): Promise<StatementPreview> {
		ensureWritable(account);
		return this.port.previewStatement(accountId(account), bankAccountId, file);
	}

	importStatement(account: AccountAccess, bankAccountId: number, file: File): Promise<StatementImport> {
		ensureWritable(account);
		return this.port.importStatement(accountId(account), bankAccountId, file);
	}

	async deleteStatement(account: AccountAccess, statementId: number): Promise<void> {
		ensureWritable(account);
		await this.port.deleteStatement(accountId(account), statementId);
	}

	movements(account: AccountAccess, filter: MovementFilter): Promise<BankMovement[]> {
		return this.port.listBankMovements(accountId(account), filter);
	}

	/** Every movement matching the filter: pages are fetched one after another until a short page. */
	async allMovements(account: AccountAccess, filter: MovementFilter): Promise<BankMovement[]> {
		const all: BankMovement[] = [];
		for (;;) {
			const page = await this.port.listBankMovements(accountId(account), {
				...filter,
				limit: MOVEMENT_PAGE_SIZE,
				offset: all.length
			});
			all.push(...page);
			if (page.length < MOVEMENT_PAGE_SIZE) return all;
		}
	}

	setIgnored(account: AccountAccess, movementId: number, ignored: boolean): Promise<BankMovement> {
		ensureWritable(account);
		return this.port.setBankMovementStatus(accountId(account), movementId, ignored ? 'IGNORED' : 'UNMATCHED');
	}

	links(account: AccountAccess, invoiceId: number): Promise<BankLinks> {
		return this.port.listBankLinks(accountId(account), invoiceId);
	}

	/**
	 * Free movements an invoice of `direction` can take, the closest amount to
	 * `remainingCents` first. The status and direction are always forced.
	 */
	async candidates(
		account: AccountAccess,
		direction: InvoiceDirection,
		remainingCents: number | null,
		filter: MovementFilter
	): Promise<BankMovement[]> {
		const forced = candidateFilter(direction);
		const found = await this.port.listBankMovements(accountId(account), {
			...filter,
			status: forced.status,
			direction: forced.direction
		});
		return rankCandidates(found, remainingCents);
	}

	link(account: AccountAccess, invoiceId: number, request: LinkRequest): Promise<BankLinks> {
		ensureWritable(account);
		return this.port.linkBankMovement(accountId(account), invoiceId, request);
	}

	async unlink(account: AccountAccess, invoiceId: number, movementId: number): Promise<void> {
		ensureWritable(account);
		await this.port.unlinkBankMovement(accountId(account), invoiceId, movementId);
	}
}

/** True when repeating the link with `confirm_amount_mismatch` can succeed. */
export function isConfirmableLinkError(error: unknown): boolean {
	const appError = toAppError(error);
	return CONFIRMABLE_LINK_CODES.some((code) => appError.hasCode(code));
}

/**
 * The text of a bank error. The server text already follows the request
 * language and carries the parameters (line, check, expected, actual), so it
 * wins; the client's own string for the code is the fallback.
 */
export function bankErrorMessage(error: unknown, translate: (key: string, params?: Record<string, string | number>) => string): string {
	const appError = toAppError(error);
	const server = appError.serverMessage();
	if (server && server.trim()) return server;
	const code = appError.detail.kind === 'server' ? appError.detail.code : '';
	const key = bankErrorKey(code);
	if (key) return translate(key);
	const [fallback, params] = appError.messageKey();
	return translate(fallback, params);
}
