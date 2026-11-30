import {
	newInvoice,
	parseWeekday,
	parseFrequency,
	parseRunStatus,
	parseAmountsIn,
	type GenerateResult,
	type RecurringInvoice,
	type RecurringRun
} from '#lib/domain';
import * as dto from './dto';

/* Wire shapes of the recurring invoice endpoints (snake_case JSON). */

export interface RecurringDto {
	id: number;
	client_id: number;
	name: string;
	notes?: string;
	currency_code: string;
	currency_symbol?: string;
	rate_currency_code: string;
	rate_currency_symbol?: string;
	items?: dto.InvoiceDto['items'];
	taxes?: dto.InvoiceDto['taxes'];
	withholdings?: dto.InvoiceDto['withholdings'];
	frequency: string;
	weekday?: string | null;
	day_of_month?: number | null;
	time: string;
	timezone: string;
	start_date: string;
	end_date?: string | null;
	active?: boolean;
	auto_send?: boolean;
	cc?: string[];
	bcc?: string[];
	sender_id?: number | null;
	mail_template_id?: number | null;
	amounts_in?: string;
	attach_pdf?: boolean;
	fiscal?: boolean;
	next_run_at?: string | null;
	last_run_at?: string | null;
}

export interface RecurringRunDto {
	id: number;
	period_key: string;
	scheduled_for: string;
	status: string;
	invoice_id?: number | null;
	error?: string | null;
	email_status?: string | null;
	rate?: number | null;
	created_at: string;
}

export interface GenerateDto {
	run: RecurringRunDto;
	invoice?: dto.InvoiceDto | null;
}

export const toRecurring = (d: RecurringDto): RecurringInvoice => ({
	id: d.id,
	clientId: d.client_id,
	name: d.name,
	template: {
		...newInvoice('issued'),
		clientId: d.client_id,
		notes: d.notes ?? '',
		currencyCode: d.currency_code,
		currencySymbol: d.currency_symbol ?? '',
		rateCurrencyCode: d.rate_currency_code,
		rateCurrencySymbol: d.rate_currency_symbol ?? '',
		items: dto.toInvoiceItems(d.items, null),
		taxes: dto.toInvoiceTaxes(d.taxes),
		withholdings: dto.toInvoiceWithholdings(d.withholdings)
	},
	schedule: {
		frequency: parseFrequency(d.frequency),
		weekday: parseWeekday(d.weekday),
		dayOfMonth: d.day_of_month ?? null,
		time: d.time,
		timezone: d.timezone,
		startDate: d.start_date,
		endDate: d.end_date ?? null
	},
	active: d.active ?? true,
	autoSend: d.auto_send ?? false,
	cc: d.cc ?? [],
	bcc: d.bcc ?? [],
	senderId: d.sender_id ?? null,
	mailTemplateId: d.mail_template_id ?? null,
	amountsIn: parseAmountsIn(d.amounts_in),
	attachPdf: d.attach_pdf ?? true,
	fiscal: d.fiscal ?? true,
	nextRunAt: d.next_run_at ?? null,
	lastRunAt: d.last_run_at ?? null
});

/** Only the schedule field that applies to the frequency is sent. */
export const fromRecurring = (r: RecurringInvoice) => ({
	client_id: r.clientId,
	name: r.name.trim(),
	notes: r.template.notes,
	currency_code: r.template.currencyCode,
	currency_symbol: r.template.currencySymbol,
	rate_currency_code: r.template.rateCurrencyCode,
	rate_currency_symbol: r.template.rateCurrencySymbol,
	items: dto.fromInvoiceItems(r.template.items),
	taxes: dto.fromInvoiceTaxes(r.template.taxes),
	withholdings: dto.fromInvoiceWithholdings(r.template.withholdings),
	frequency: r.schedule.frequency,
	weekday: r.schedule.frequency === 'weekly' ? r.schedule.weekday : null,
	day_of_month: r.schedule.frequency === 'monthly' ? r.schedule.dayOfMonth : null,
	time: r.schedule.time,
	timezone: r.schedule.timezone.trim(),
	start_date: r.schedule.startDate,
	end_date: r.schedule.endDate && r.schedule.endDate.trim() !== '' ? r.schedule.endDate : null,
	active: r.active,
	auto_send: r.autoSend,
	cc: r.cc,
	bcc: r.bcc,
	sender_id: r.senderId,
	mail_template_id: r.mailTemplateId,
	amounts_in: r.amountsIn,
	attach_pdf: r.attachPdf,
	fiscal: r.fiscal
});

export const toRun = (d: RecurringRunDto): RecurringRun => ({
	id: d.id,
	periodKey: d.period_key,
	scheduledFor: d.scheduled_for,
	status: parseRunStatus(d.status),
	invoiceId: d.invoice_id ?? null,
	error: d.error ?? null,
	emailStatus: d.email_status ?? null,
	rate: d.rate ?? null,
	createdAt: d.created_at
});

export const toGenerateResult = (d: GenerateDto): GenerateResult => ({
	run: toRun(d.run),
	invoice: d.invoice ? dto.toInvoice(d.invoice) : null
});
