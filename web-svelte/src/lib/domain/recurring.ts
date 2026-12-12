import { DEFAULT_BACKUP_TIMEZONE, type Weekday } from './backup';
import { billableItems, newInvoice, total, type Invoice } from './invoice';
import { CURRENT_AMOUNTS_VERSION, roundMoney } from './money';
import { parseDate } from './format';
import { recipientsValid } from './recipients';

export const RECURRING_FREQUENCIES = ['weekly', 'biweekly', 'monthly'] as const;
export type RecurringFrequency = (typeof RECURRING_FREQUENCIES)[number];

export const RECURRING_RUN_STATUSES = ['created', 'failed', 'skipped'] as const;
/** `failed` also stands for any status this client does not know. */
export type RecurringRunStatus = (typeof RECURRING_RUN_STATUSES)[number];

import { AMOUNTS_IN, baseCurrencyConflict, parseAmountsIn, type AmountsIn } from './amounts-in';

export { AMOUNTS_IN, parseAmountsIn, type AmountsIn };

export const MIN_RECURRING_DAY = 1;
export const MAX_RECURRING_DAY = 31;
/** Days after this one run on the last day of shorter months. */
export const LAST_SAFE_DAY = 28;
const TIME_PATTERN = /^([01]\d|2[0-3]):[0-5]\d$/;

export interface RecurringSchedule {
	frequency: RecurringFrequency;
	/** Weekly only. */
	weekday: Weekday | null;
	/** Monthly only, 1..31. */
	dayOfMonth: number | null;
	/** Local `HH:MM` in `timezone`. */
	time: string;
	timezone: string;
	/** `YYYY-MM-DD`. */
	startDate: string;
	endDate: string | null;
}

/**
 * A per-client template that the server turns into a pending invoice on a
 * schedule. `template` holds the invoice content (items, taxes, withholdings,
 * currencies, notes); its number, date, rate and status are not part of it.
 */
export interface RecurringInvoice {
	id: number | null;
	clientId: number;
	name: string;
	template: Invoice;
	schedule: RecurringSchedule;
	/** Generates invoices while true. */
	active: boolean;
	/** Emails each generated invoice to the client's billing address. */
	autoSend: boolean;
	/** Whether the generated notes email their PDF besides the attachments (notes inherit it). */
	attachPdf: boolean;
	/** Extra recipients of every email of the generated invoices. */
	cc: string[];
	bcc: string[];
	/** Mail sender of the generated emails; null uses the account default. */
	senderId: number | null;
	/** Mail template of the generated emails; null uses the account default. */
	mailTemplateId: number | null;
	/**
	 * `invoice`: item prices are in the template's invoice currency. `base`: they are
	 * in the rate (base) currency and the invoice (final) currency is converted at generation.
	 */
	amountsIn: AmountsIn;
	/** Whether the generated notes are fiscal (fiscal numbers) or non-fiscal (`NF-` numbers). */
	fiscal: boolean;
	/** Empty while paused or past the end date. */
	nextRunAt: string | null;
	lastRunAt: string | null;
}

export interface RecurringRun {
	id: number;
	periodKey: string;
	scheduledFor: string;
	status: RecurringRunStatus;
	invoiceId: number | null;
	error: string | null;
	emailStatus: string | null;
	/** Units of the final currency per base unit used by a base-currency run. */
	rate: number | null;
	createdAt: string;
}

/** Answer of "Generate now": the run and the created invoice (null when none was made). */
export interface GenerateResult {
	run: RecurringRun;
	invoice: Invoice | null;
}

export function parseFrequency(value: string | null | undefined): RecurringFrequency {
	const lower = (value ?? '').trim().toLowerCase();
	return RECURRING_FREQUENCIES.find((frequency) => frequency === lower) ?? 'monthly';
}

export function parseRunStatus(value: string | null | undefined): RecurringRunStatus {
	const lower = (value ?? '').trim().toLowerCase();
	return RECURRING_RUN_STATUSES.find((status) => status === lower) ?? 'failed';
}

export function newRecurring(clientId: number): RecurringInvoice {
	const template = newInvoice('issued');
	return {
		id: null,
		clientId,
		name: '',
		template,
		schedule: {
			frequency: 'monthly',
			weekday: null,
			dayOfMonth: 1,
			time: '09:00',
			timezone: DEFAULT_BACKUP_TIMEZONE,
			startDate: template.date,
			endDate: null
		},
		active: true,
		autoSend: false,
		attachPdf: true,
		cc: [],
		bcc: [],
		senderId: null,
		mailTemplateId: null,
		amountsIn: 'invoice',
		fiscal: true,
		nextRunAt: null,
		lastRunAt: null
	};
}

/** Days 29-31 run on the last day of months that are shorter. */
export const clampsToMonthEnd = (day: number | null): boolean => day !== null && day > LAST_SAFE_DAY;

/** Automatic emailing needs the client's billing address. */
export const autoSendBlocked = (billingEmail: string): boolean => billingEmail.trim() === '';

/** A base-currency template needs a final currency different from its base. */
export const baseCurrencySame = (recurring: RecurringInvoice): boolean =>
	baseCurrencyConflict(recurring.amountsIn, recurring.template.currencyCode, recurring.template.rateCurrencyCode);

/**
 * Total in the final currency of a base-currency template at `rate`, converting
 * each unit price (rounded to cents) before the line totals, like the server. The
 * notes a template generates are created now, so they take the current version.
 */
export function previewConvertedTotal(template: Invoice, rate: number): number {
	const items = template.items.map((item) => ({ ...item, unitPrice: roundMoney(CURRENT_AMOUNTS_VERSION, item.unitPrice * rate) }));
	return total({ ...template, items, amountsVersion: CURRENT_AMOUNTS_VERSION });
}

/** i18n key of the first problem the server would reject, or null. */
export function validateRecurring(recurring: RecurringInvoice): string | null {
	const { schedule } = recurring;
	if (recurring.name.trim() === '') return 'recurring.err_name';
	if (billableItems(recurring.template.items).length === 0) return 'recurring.err_items';
	if (baseCurrencySame(recurring)) return 'recurring.err_base_same';
	if (schedule.frequency === 'weekly' && schedule.weekday === null) return 'recurring.err_weekday';
	if (schedule.frequency === 'monthly') {
		const day = schedule.dayOfMonth;
		if (day === null || !Number.isInteger(day) || day < MIN_RECURRING_DAY || day > MAX_RECURRING_DAY) return 'recurring.err_day';
	}
	if (!recipientsValid(recurring.cc.join(' ')) || !recipientsValid(recurring.bcc.join(' '))) return 'recurring.err_recipients';
	if (!TIME_PATTERN.test(schedule.time)) return 'recurring.err_time';
	if (schedule.timezone.trim() === '') return 'recurring.err_timezone';
	if (parseDate(schedule.startDate) === null) return 'recurring.err_start';
	if (schedule.endDate !== null && schedule.endDate.trim() !== '') {
		if (parseDate(schedule.endDate) === null || schedule.endDate < schedule.startDate) return 'recurring.err_end';
	}
	return null;
}

/** Auto-send is on but the PDF is left out: generated notes have no attachments, so nothing would go out (a warning, never a block). */
export const autoSendWithoutPdf = (recurring: Pick<RecurringInvoice, 'autoSend' | 'attachPdf'>): boolean => recurring.autoSend && !recurring.attachPdf;
