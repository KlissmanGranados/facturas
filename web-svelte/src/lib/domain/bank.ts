import type { InvoiceDirection } from './invoice';

/** Known Venezuelan banks (code → name); any other 4-digit code is accepted by the server. */
export const KNOWN_BANKS = [
	{ code: '0134', name: 'Banesco' },
	{ code: '0102', name: 'Banco de Venezuela' },
	{ code: '0105', name: 'Mercantil' },
	{ code: '0108', name: 'Provincial' },
	{ code: '9901', name: 'Binance' }
] as const;

/** Pseudo bank code of a Binance account (not a SUDEBAN code); its account is held in USDT. */
export const BINANCE_BANK_CODE = '9901';
export const BINANCE_CURRENCY = 'USDT';

export const DEFAULT_BANK_CURRENCY = 'VES';
export const BANK_CODE_LENGTH = 4;
export const MAX_ACCOUNT_MASK = 40;
export const MOVEMENT_PAGE_SIZE = 100;

export const MOVEMENT_STATUSES = ['UNMATCHED', 'MATCHED'] as const;
export type MovementStatus = (typeof MOVEMENT_STATUSES)[number];

/** Credit: money in (amount > 0, pays an issued invoice). Debit: money out (pays a received one). */
export type MovementDirection = 'credit' | 'debit';

export interface BankAccount {
	id: number | null;
	bankCode: string;
	bankName: string | null;
	alias: string;
	accountMask: string;
	currencyCode: string;
	/** Imported movements of the account; the account cannot be deleted while it is above zero. */
	movementCount: number;
}

export interface StatementImport {
	id: number;
	bankAccountId: number;
	format: string | null;
	fileName: string;
	status: 'COMPLETED' | 'FAILED';
	/** `YYYY-MM-DD` dates (calendar dates, never converted). */
	periodFrom: string | null;
	periodTo: string | null;
	rowsTotal: number;
	rowsInserted: number;
	rowsDuplicated: number;
	errorCode: string | null;
	errorLine: number | null;
	uploadedAt: string;
}

export interface BankMovement {
	id: number;
	bankAccountId: number;
	importId: number;
	/** `YYYY-MM-DD` calendar date. */
	bookedOn: string;
	reference: string;
	description: string;
	amount: number;
	amountCents: number;
	direction: MovementDirection;
	reconciliationStatus: MovementStatus;
	linkedInvoiceId: number | null;
	/** The savings pocket whose movement it backs. */
	linkedPocketId: number | null;
}

export interface PreviewRow {
	lineNo: number;
	bookedOn: string;
	reference: string;
	description: string;
	amount: number;
	amountCents: number;
	direction: MovementDirection;
	isDuplicate: boolean;
}

export interface StatementPreview {
	format: string;
	periodFrom: string | null;
	periodTo: string | null;
	rowsTotal: number;
	rowsNew: number;
	rowsDuplicated: number;
	totalCredits: number;
	totalDebits: number;
	rows: PreviewRow[];
}

export interface BankLink {
	id: number;
	invoiceId: number;
	movementId: number;
	linkedAt: string;
	movement: BankMovement;
}

/** The links of an invoice; totals are in `currencyCode`, `null` when not expressible. */
export interface BankLinks {
	currencyCode: string;
	links: BankLink[];
	applied: number;
	appliedCents: number;
	amountDue: number | null;
	amountDueCents: number | null;
	remaining: number | null;
	remainingCents: number | null;
}

export interface LinkRequest {
	movementId: number;
	confirmAmountMismatch: boolean;
	markPaid: boolean;
}

export interface MovementFilter {
	status: MovementStatus | '';
	direction: MovementDirection | '';
	q: string;
	amount: string;
	dateFrom: string;
	dateTo: string;
	bankAccountId: number | null;
	limit?: number;
	offset?: number;
}

export function emptyMovementFilter(): MovementFilter {
	return { status: '', direction: '', q: '', amount: '', dateFrom: '', dateTo: '', bankAccountId: null };
}

/** How many movement filter fields hold a value (blank ones do not count). */
export function activeMovementFilterCount(filter: MovementFilter): number {
	const texts = [filter.status, filter.direction, filter.q, filter.amount, filter.dateFrom, filter.dateTo];
	return texts.filter((value) => value.trim() !== '').length + (filter.bankAccountId === null ? 0 : 1);
}

export function newBankAccount(): BankAccount {
	return {
		id: null,
		bankCode: KNOWN_BANKS[0].code,
		bankName: null,
		alias: '',
		accountMask: '',
		currencyCode: DEFAULT_BANK_CURRENCY,
		movementCount: 0
	};
}

export function parseMovementStatus(value: string): MovementStatus {
	const upper = value.trim().toUpperCase();
	return MOVEMENT_STATUSES.find((status) => status === upper) ?? 'UNMATCHED';
}

export function parseMovementDirection(value: string, amountCents: number): MovementDirection {
	const lower = value.trim().toLowerCase();
	if (lower === 'credit' || lower === 'debit') return lower;
	return amountCents < 0 ? 'debit' : 'credit';
}

/** Currency to offer after the bank changes: USDT for Binance, back to VES when leaving it; any other choice is kept. */
export function currencyForBank(bankCode: string, current: string): string {
	const code = current.trim().toUpperCase();
	if (bankCode.trim() === BINANCE_BANK_CODE) return code === DEFAULT_BANK_CURRENCY || code === '' ? BINANCE_CURRENCY : current;
	return code === BINANCE_CURRENCY ? DEFAULT_BANK_CURRENCY : current;
}

/** Name of a known bank code, otherwise null. */
export function knownBankName(code: string): string | null {
	return KNOWN_BANKS.find((bank) => bank.code === code.trim())?.name ?? null;
}

/** A credit pays an issued invoice (Cobrar), a debit a received one (Pagar). */
export function movementDirectionFor(direction: InvoiceDirection): MovementDirection {
	return direction === 'received' ? 'debit' : 'credit';
}

/** The movement list the picker shows: only free movements of the invoice's direction. */
export function candidateFilter(direction: InvoiceDirection): MovementFilter {
	return { ...emptyMovementFilter(), status: 'UNMATCHED', direction: movementDirectionFor(direction) };
}

/**
 * Orders candidate movements for an invoice: the closest absolute amount to what
 * is still unpaid first, then the most recent booking date. Without a remaining
 * amount only the date decides. Never mutates its input.
 */
export function rankCandidates(movements: BankMovement[], remainingCents: number | null): BankMovement[] {
	const distance = (movement: BankMovement) =>
		remainingCents === null ? 0 : Math.abs(Math.abs(movement.amountCents) - Math.abs(remainingCents));
	return [...movements].sort(
		(a, b) => distance(a) - distance(b) || b.bookedOn.localeCompare(a.bookedOn) || b.id - a.id
	);
}

/** "Mark as paid" is only offered while the invoice is still pending. */
export function canMarkPaid(status: string): boolean {
	return status === 'PENDIENTE';
}

export function isLinked(movement: BankMovement): boolean {
	return movement.reconciliationStatus === 'MATCHED';
}

/** Server code of a link whose amount is outside the tolerance (retry with confirmation). */
export const ERROR_AMOUNT_MISMATCH = 'reconciliation.amount_mismatch';
export const ERROR_CURRENCY_MISMATCH = 'reconciliation.currency_mismatch';
export const ERROR_ALREADY_IMPORTED = 'statement.already_imported';

/** Codes whose link attempt can be repeated with `confirm_amount_mismatch`. */
export const CONFIRMABLE_LINK_CODES = [ERROR_AMOUNT_MISMATCH, ERROR_CURRENCY_MISMATCH] as const;

const BANK_ERROR_KEYS: Record<string, string> = {
	'statement.already_imported': 'bank_err.already_imported',
	'statement.unsupported_format': 'bank_err.unsupported_format',
	'statement.unreadable': 'bank_err.unreadable',
	'statement.parse_failed': 'bank_err.parse_failed',
	'statement.validation_failed': 'bank_err.validation_failed',
	'statement.totals_mismatch': 'bank_err.totals_mismatch',
	'bank_account.in_use': 'bank_err.account_in_use',
	'bank_account.code_invalid': 'bank_err.code_invalid',
	'bank_account.alias_required': 'bank_err.alias_required',
	'bank_account.currency_invalid': 'bank_err.currency_invalid',
	'bank_account.mask_invalid': 'bank_err.mask_invalid',
	'reconciliation.invoice_annulled': 'bank_err.invoice_annulled',
	'reconciliation.direction_mismatch': 'bank_err.direction_mismatch',
	'reconciliation.movement_already_linked': 'bank_err.movement_already_linked',
	'reconciliation.amount_mismatch': 'bank_err.amount_mismatch',
	'reconciliation.currency_mismatch': 'bank_err.currency_mismatch',
	'reconciliation.invoice_has_links': 'bank_err.invoice_has_links',
	'reconciliation.link_not_found': 'bank_err.link_not_found'
};

/** i18n key of the client's own text for a bank error code, or null for an unknown code. */
export function bankErrorKey(code: string): string | null {
	return BANK_ERROR_KEYS[code] ?? null;
}

const MASK_VISIBLE = 4;

/** Display form of an account number: bullets plus its last four characters; short values stay as they are. */
export function maskedAccountNumber(value: string): string {
	const text = value.trim();
	return text.length <= MASK_VISIBLE ? text : `•••• ${text.slice(-MASK_VISIBLE)}`;
}
