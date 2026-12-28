import {
	parseMovementDirection,
	parseMovementStatus,
	type BankAccount,
	type BankLink,
	type BankLinks,
	type BankMovement,
	type LinkRequest,
	type MovementFilter,
	type PreviewRow,
	type StatementImport,
	type StatementPreview
} from '#lib/domain';

/* Wire shapes of the bank endpoints (snake_case JSON). Dates are `YYYY-MM-DD` and stay strings. */

export interface BankAccountDto {
	id: number;
	bank_code: string;
	bank_name?: string | null;
	alias: string;
	account_mask?: string | null;
	currency_code: string;
	movement_count?: number;
}

export interface StatementImportDto {
	id: number;
	bank_account_id: number;
	format?: string | null;
	file_name: string;
	status?: string | null;
	period_from?: string | null;
	period_to?: string | null;
	rows_total?: number;
	rows_inserted?: number;
	rows_duplicated?: number;
	error_code?: string | null;
	error_line?: number | null;
	uploaded_at?: string | null;
}

export interface PreviewRowDto {
	line_no: number;
	booked_on: string;
	reference: string;
	description?: string | null;
	amount: number;
	amount_cents: number;
	direction?: string;
	is_duplicate?: boolean;
}

export interface StatementPreviewDto {
	format: string;
	period_from?: string | null;
	period_to?: string | null;
	rows_total?: number;
	rows_new?: number;
	rows_duplicated?: number;
	total_credits?: number;
	total_debits?: number;
	rows?: PreviewRowDto[];
}

export interface BankMovementDto {
	id: number;
	bank_account_id: number;
	import_id: number;
	booked_on: string;
	reference: string;
	description?: string | null;
	amount: number;
	amount_cents: number;
	direction?: string;
	reconciliation_status?: string;
	linked_invoice_id?: number | null;
	linked_pocket_id?: number | null;
}

export interface BankLinkDto {
	id: number;
	invoice_id: number;
	movement_id: number;
	linked_at?: string | null;
	movement: BankMovementDto;
}

export interface BankLinksDto {
	currency_code?: string;
	links?: BankLinkDto[];
	applied?: number;
	applied_cents?: number;
	amount_due?: number | null;
	amount_due_cents?: number | null;
	remaining?: number | null;
	remaining_cents?: number | null;
}

export const toBankAccount = (dto: BankAccountDto): BankAccount => ({
	id: dto.id,
	bankCode: dto.bank_code,
	bankName: dto.bank_name ?? null,
	alias: dto.alias,
	accountMask: dto.account_mask ?? '',
	currencyCode: dto.currency_code,
	movementCount: dto.movement_count ?? 0
});

export const fromBankAccount = (account: BankAccount) => ({
	bank_code: account.bankCode.trim(),
	alias: account.alias.trim(),
	account_mask: account.accountMask.trim(),
	currency_code: account.currencyCode.trim().toUpperCase()
});

export const toStatementImport = (dto: StatementImportDto): StatementImport => ({
	id: dto.id,
	bankAccountId: dto.bank_account_id,
	format: dto.format ?? null,
	fileName: dto.file_name,
	status: dto.status === 'FAILED' ? 'FAILED' : 'COMPLETED',
	periodFrom: dto.period_from ?? null,
	periodTo: dto.period_to ?? null,
	rowsTotal: dto.rows_total ?? 0,
	rowsInserted: dto.rows_inserted ?? 0,
	rowsDuplicated: dto.rows_duplicated ?? 0,
	errorCode: dto.error_code ?? null,
	errorLine: dto.error_line ?? null,
	uploadedAt: dto.uploaded_at ?? ''
});

const toPreviewRow = (dto: PreviewRowDto): PreviewRow => ({
	lineNo: dto.line_no,
	bookedOn: dto.booked_on,
	reference: dto.reference,
	description: dto.description ?? '',
	amount: dto.amount,
	amountCents: dto.amount_cents,
	direction: parseMovementDirection(dto.direction ?? '', dto.amount_cents),
	isDuplicate: dto.is_duplicate === true
});

export const toStatementPreview = (dto: StatementPreviewDto): StatementPreview => ({
	format: dto.format,
	periodFrom: dto.period_from ?? null,
	periodTo: dto.period_to ?? null,
	rowsTotal: dto.rows_total ?? 0,
	rowsNew: dto.rows_new ?? 0,
	rowsDuplicated: dto.rows_duplicated ?? 0,
	totalCredits: dto.total_credits ?? 0,
	totalDebits: dto.total_debits ?? 0,
	rows: (dto.rows ?? []).map(toPreviewRow)
});

export const toBankMovement = (dto: BankMovementDto): BankMovement => ({
	id: dto.id,
	bankAccountId: dto.bank_account_id,
	importId: dto.import_id,
	bookedOn: dto.booked_on,
	reference: dto.reference,
	description: dto.description ?? '',
	amount: dto.amount,
	amountCents: dto.amount_cents,
	direction: parseMovementDirection(dto.direction ?? '', dto.amount_cents),
	reconciliationStatus: parseMovementStatus(dto.reconciliation_status ?? ''),
	linkedInvoiceId: dto.linked_invoice_id ?? null,
	linkedPocketId: dto.linked_pocket_id ?? null
});

const toBankLink = (dto: BankLinkDto): BankLink => ({
	id: dto.id,
	invoiceId: dto.invoice_id,
	movementId: dto.movement_id,
	linkedAt: dto.linked_at ?? '',
	movement: toBankMovement(dto.movement)
});

export const toBankLinks = (dto: BankLinksDto): BankLinks => ({
	currencyCode: dto.currency_code ?? 'VES',
	links: (dto.links ?? []).map(toBankLink),
	applied: dto.applied ?? 0,
	appliedCents: dto.applied_cents ?? 0,
	amountDue: dto.amount_due ?? null,
	amountDueCents: dto.amount_due_cents ?? null,
	remaining: dto.remaining ?? null,
	remainingCents: dto.remaining_cents ?? null
});

export const fromLinkRequest = (request: LinkRequest) => ({
	movement_id: request.movementId,
	confirm_amount_mismatch: request.confirmAmountMismatch,
	mark_paid: request.markPaid
});

/** Only the filters with a value travel, like the invoice search. */
export function movementQuery(filter: MovementFilter): Record<string, string> {
	const query: Record<string, string> = {};
	const pairs: [string, string][] = [
		['status', filter.status],
		['direction', filter.direction],
		['q', filter.q.trim()],
		['amount', filter.amount.trim()],
		['from', filter.dateFrom],
		['to', filter.dateTo],
		['bank_account_id', filter.bankAccountId === null ? '' : String(filter.bankAccountId)],
		['limit', filter.limit === undefined ? '' : String(filter.limit)],
		['offset', filter.offset === undefined ? '' : String(filter.offset)]
	];
	for (const [name, value] of pairs) if (value) query[name] = value;
	return query;
}

/** The export endpoint accepts the same validated filters as the movement list, without pagination. */
export function movementExportFilter(filter: MovementFilter): Record<string, string | number> {
	const query: Record<string, string | number> = movementQuery(filter);
	delete query.limit;
	delete query.offset;
	if (query.bank_account_id !== undefined) query.bank_account_id = Number(query.bank_account_id);
	return query;
}
