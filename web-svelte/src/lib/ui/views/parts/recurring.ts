import { amount, autoSendBlocked, autoSendWithoutPdf, billableItems, clampsToMonthEnd, rate as formatRate, total, type Invoice, type InvoiceItem, type RecurringInvoice, type RecurringSchedule, type Weekday } from '#lib/domain';
import type { Params } from '#lib/i18n/catalog';
import { EditorState } from '../../editor.svelte';

type Translate = (key: string, params?: Params) => string;

export function weekdayLabel(day: Weekday, translate: Translate): string {
	return translate(`recurring.weekday_${day}`);
}

/** "Mensual, día 15 a las 09:00"; days 29-31 add that short months use their last day. */
export function scheduleSummary(schedule: RecurringSchedule, translate: Translate): string {
	const time = schedule.time;
	if (schedule.frequency === 'weekly') {
		const weekday = schedule.weekday ? weekdayLabel(schedule.weekday, translate) : '';
		return translate('recurring.summary_weekly', { weekday, time });
	}
	if (schedule.frequency === 'biweekly') return translate('recurring.summary_biweekly', { time });
	const base = translate('recurring.summary_monthly', { day: schedule.dayOfMonth ?? 1, time });
	return clampsToMonthEnd(schedule.dayOfMonth) ? `${base} ${translate('recurring.summary_clamp')}` : base;
}

/**
 * State of the "send automatically" switch: off for readers, and off with an
 * explanation while the client has no billing email. An already-on flag can
 * always be switched off.
 */
export function autoSendToggle(
	billingEmail: string,
	autoSend: boolean,
	canWrite: boolean
): { disabled: boolean; reason: string | null } {
	if (!canWrite) return { disabled: true, reason: null };
	if (!autoSend && autoSendBlocked(billingEmail)) return { disabled: true, reason: 'recurring.auto_send_no_email' };
	return { disabled: false, reason: null };
}

const EMAIL_STATUS_KEYS: Record<string, string> = {
	sent: 'recurring.email_sent',
	failed: 'recurring.email_failed',
	skipped: 'recurring.email_skipped',
	pending: 'recurring.email_pending'
};

/** Localized email outcome of a run; an unknown value is shown as the server sent it. */
export function runEmailLabel(status: string | null, translate: Translate): string {
	if (status === null || status === '') return '-';
	const key = EMAIL_STATUS_KEYS[status];
	return key ? translate(key) : status;
}

/** i18n key of the non-blocking warning shown where auto-send is on but the PDF is left out; null otherwise. */
export function autoSendPdfWarning(recurring: Pick<RecurringInvoice, 'autoSend' | 'attachPdf'>): string | null {
	return autoSendWithoutPdf(recurring) ? 'recurring.attach_pdf_warning' : null;
}

/** Localized reason of a run; `nothing_to_send` (auto-send with no PDF and no attachments) has its own text, anything else is shown as the server sent it. */
export function runErrorLabel(error: string | null, translate: Translate): string | null {
	if (error === null || error === '') return null;
	return error === 'nothing_to_send' ? translate('recurring.error_nothing_to_send') : error;
}

/**
 * An invoice editor state over the template content, so the template form reuses
 * the invoice editor cards. Unlike a new invoice, a saved template keeps its lines.
 */
export function templateEditor(template: Invoice): EditorState {
	const editor = new EditorState(template);
	if (template.items.length > 0) editor.items = structuredClone(template.items);
	return editor;
}

/** The template with the content edited in the invoice editor (blank lines dropped). */
export function applyTemplateEditor(recurring: RecurringInvoice, invoice: Invoice, items: InvoiceItem[]): RecurringInvoice {
	return { ...recurring, template: { ...invoice, items: billableItems(items) } };
}

/** "1.200,00 USD → VES" for a template with base-currency amounts; null otherwise. */
export function amountsSummary(recurring: RecurringInvoice, translate: Translate): string | null {
	if (recurring.amountsIn !== 'base') return null;
	const { template } = recurring;
	return translate('recurring.summary_base', {
		total: amount(total({ ...template, items: billableItems(template.items) })),
		base: template.rateCurrencyCode,
		final: template.currencyCode
	});
}

/** "Tasa: 1 USD = 40,00 Bs" for a run that converted at a rate; null when it used none. */
export function runRateLabel(rate: number | null, template: Invoice, translate: Translate): string | null {
	if (rate === null) return null;
	const symbol = template.currencySymbol.trim();
	return translate('recurring.run_rate', {
		base: template.rateCurrencyCode,
		rate: formatRate(rate),
		final: symbol === '' ? template.currencyCode : symbol
	});
}
