import {
	billableItems,
	amount,
	effectiveSubtrahend,
	hasSubtrahend,
	rate as formatRate,
	money,
	CURRENT_AMOUNTS_VERSION,
	convertedUnitPrice,
	itemSubtotal,
	needsExchangeRate,
	total,
	totalInRateCurrency,
	subtrahendConverted,
	type RateContext,
	newInvoice,
	parseDate,
	percent,
	PRESET_CURRENCIES,
	toInvoiceTax,
	withholdingsWithUnavailableCurrency,
	toInvoiceWithholding,
	withholdingApplicable,
	type AmountsVersion,
	type AppSettings,
	type Client,
	type Invoice,
	type InvoiceDirection,
	type InvoiceItem,
	type InvoiceTax,
	type InvoiceWithholding,
	type Tax,
	type Withholding
} from '#lib/domain';
import type { Params } from '#lib/i18n/catalog';

/** Separator of the contact fields under the picked client. */
export const LIST_SEPARATOR = '  ·  ';
const LOCATION_SEPARATOR = ', ';

/** A filter date triggers the search only when it is blank or a real date. */
export function validOrEmpty(value: string): boolean {
	return value.trim() === '' || parseDate(value) !== null;
}

/** Status shown next to a listed invoice: unsaved while the editor holds changes to it. */
export function rowStatus(invoice: Invoice, editor: { invoice: Invoice; isDirty: boolean }): 'unsaved' | 'issued' {
	return invoice.id !== null && editor.invoice.id === invoice.id && editor.isDirty ? 'unsaved' : 'issued';
}

/**
 * A blank invoice of the direction: the account currency, the default taxes
 * and the suggested number of its sequence (a preview; the server assigns the
 * final one).
 */
export function draftInvoice(
	direction: InvoiceDirection,
	settings: Pick<AppSettings, 'currencyCode' | 'currencySymbol'>,
	taxes: Tax[],
	suggestedNumber: string,
	withholdings: Withholding[] = []
): Invoice {
	const defaultTaxes = taxes
		.filter((tax) => tax.active && tax.isDefault)
		.reduce<InvoiceTax[]>((lines, tax) => [...lines, toInvoiceTax(tax, lines)], []);
	// A withholding computed on the taxes is meaningless (always zero) without a tax; one on a specific tax needs that tax.
	const defaultWithholdings = withholdings
		.filter((item) => item.active && item.isDefault && (item.base !== 'taxes' || defaultTaxes.length > 0) && withholdingApplicable(item, defaultTaxes))
		.map((item) => toInvoiceWithholding(item, defaultTaxes));
	return {
		...newInvoice(direction),
		invoiceNumber: suggestedNumber,
		currencyCode: settings.currencyCode,
		currencySymbol: settings.currencySymbol,
		exchangeRate: 1,
		rateCurrencyCode: settings.currencyCode,
		rateCurrencySymbol: settings.currencySymbol,
		taxes: defaultTaxes,
		withholdings: defaultWithholdings
	};
}

export interface PartyBlock {
	/** `null` when the party is not known yet (no client picked, issuer not configured). */
	name: string | null;
	lines: string[];
}

const nonBlank = (lines: string[]) => lines.map((line) => line.trim()).filter(Boolean);

function accountParty(settings: AppSettings): PartyBlock {
	const name = settings.issuerName.trim();
	return {
		name: name || null,
		lines: nonBlank([settings.issuerDocument, settings.issuerAddress, settings.issuerPhone, settings.issuerEmail])
	};
}

function counterparty(client: Client | undefined): PartyBlock {
	if (!client) return { name: null, lines: [] };
	return {
		name: client.name,
		lines: nonBlank([`${client.documentType} ${client.documentNumber}`, locationLine(client), client.phone, client.email])
	};
}

/**
 * The two party blocks of the sheet: the account in the header issuer position
 * and the counterparty under the label (collected from / paid to), for both
 * directions, as in the server's PDF.
 */
export function sheetParties(
	direction: InvoiceDirection,
	settings: AppSettings,
	client: Client | undefined
): { header: PartyBlock; billTo: PartyBlock } {
	const account = accountParty(settings);
	const other = counterparty(client);
	return { header: account, billTo: other };
}

/**
 * Who withholds on the invoice: the payer. Issued, the client pays; received,
 * the account issuer does. `null` when the name is unknown (no subtitle).
 */
export function withholdingAgent(
	direction: InvoiceDirection,
	settings: AppSettings,
	client: Client | undefined
): { name: string; document: string } | null {
	const name = (direction === 'received' ? settings.issuerName : client?.name ?? '').trim();
	if (!name) return null;
	const document =
		direction === 'received'
			? settings.issuerDocument.trim()
			: client && client.documentNumber.trim()
				? `${client.documentType} ${client.documentNumber}`.trim()
				: '';
	return { name, document };
}

/** The server assigns every note number (collection and payment notes); nobody types it. */
export function numberEditable(_invoice: Invoice): boolean {
	return false;
}

/** A payment note needs the reference its supplier gave it; collection notes have none. */
export function supplierReferenceMissing(invoice: Invoice): boolean {
	return invoice.direction === 'received' && invoice.supplierReference.trim() === '';
}

/** The draft as it would be saved: only the lines with a description, and the current rounding version, which saving stores. */
export function editorDocument(invoice: Invoice, items: InvoiceItem[]): Invoice {
	return { ...invoice, amountsVersion: CURRENT_AMOUNTS_VERSION, items: billableItems(items) };
}

export function sameCurrency(a: string, b: string): boolean {
	return a.trim().toUpperCase() === b.trim().toUpperCase();
}

export interface CurrencyOption {
	code: string;
	symbol: string;
	name: string;
	/** The invoice's rate (reference) currency. */
	reference: boolean;
}

/**
 * The preset currencies, plus the rate, account and invoice currencies when
 * they are not presets (named by their code).
 */
export function currencyOptions(
	invoice: Invoice,
	settings: Pick<AppSettings, 'currencyCode' | 'currencySymbol'>,
	nameOf: (code: string) => string
): CurrencyOption[] {
	const base = invoice.rateCurrencyCode;
	const options = PRESET_CURRENCIES.map(([code, symbol]) => ({ code, symbol, name: nameOf(code) }));
	const extra: Array<[string, string]> = [
		[base, invoice.rateCurrencySymbol],
		[settings.currencyCode, settings.currencySymbol],
		[invoice.currencyCode, invoice.currencySymbol]
	];
	for (const [code, symbol] of extra) {
		if (!options.some((option) => sameCurrency(option.code, code))) options.push({ code, symbol, name: code });
	}
	return options.map((option) => ({ ...option, reference: sameCurrency(option.code, base) }));
}

/** Rate for a newly picked currency: 1 for the reference one, else the suggested rate (or 0, to be typed). */
export function exchangeRateFor(code: string, base: string, suggested: number | null | undefined): number {
	return sameCurrency(code, base) ? 1 : (suggested ?? 0);
}

/** The source line and disclaimer show only while the field still holds the suggested rate. */
export function suggestionShown(rate: number, suggestion: { rate: number } | null): boolean {
	return suggestion !== null && rate === suggestion.rate;
}

export function clientMatches(client: Client, query: string): boolean {
	const needle = query.trim().toLowerCase();
	return needle === '' || `${client.name} ${client.documentNumber}`.toLowerCase().includes(needle);
}

/** Email, phone and city of the picked client, the non-blank ones. */
export function contactLine(client: Client): string {
	return [client.email, client.phone, client.city].filter((value) => value.trim() !== '').join(LIST_SEPARATOR);
}

/** `address, city` on the invoice sheet. */
export function locationLine(client: Client): string {
	return [client.address.trim(), client.city.trim()].filter((value) => value !== '').join(LOCATION_SEPARATOR);
}

export interface CatalogTaxChoice {
	tax: Tax;
	on: boolean;
	/** The rate stored on the invoice when applied, else the catalog rate. */
	rate: number;
	/** Applied with a rate that differs from the catalog. */
	changed: boolean;
}

export interface ExtraTaxChoice {
	tax: InvoiceTax;
	/** Position in the applied taxes. */
	index: number;
}

/** Active catalog taxes to tick, and applied taxes no longer in the active catalog. */
export function taxChoices(catalog: Tax[], applied: InvoiceTax[]): { catalog: CatalogTaxChoice[]; extra: ExtraTaxChoice[] } {
	const active = catalog.filter((tax) => tax.active);
	const choices = active.map((tax) => {
		const found = applied.find((item) => item.taxId === tax.id);
		const rate = found ? found.rate : tax.rate;
		return { tax, on: found !== undefined, rate, changed: found !== undefined && Math.abs(rate - tax.rate) > Number.EPSILON };
	});
	const extra = applied.flatMap((tax, index) =>
		active.some((item) => item.id !== null && item.id === tax.taxId) ? [] : [{ tax, index }]
	);
	return { catalog: choices, extra };
}

/** Removes the catalog tax from the applied ones, or applies it with the catalog rate. */
export function toggleTax(applied: InvoiceTax[], tax: Tax): InvoiceTax[] {
	const position = applied.findIndex((item) => item.taxId === tax.id);
	return position >= 0 ? applied.filter((_, i) => i !== position) : [...applied, toInvoiceTax(tax, applied)];
}

/**
 * Removes the tax line at `index`. A withholding on that tax cannot stay without it, so it is removed
 * too and returned in `dropped` (the editor tells the user).
 */
export function removeTaxLine(
	taxes: InvoiceTax[],
	withholdings: InvoiceWithholding[],
	index: number
): { taxes: InvoiceTax[]; withholdings: InvoiceWithholding[]; dropped: InvoiceWithholding[] } {
	const removed = taxes[index];
	const remaining = taxes.filter((_, i) => i !== index);
	if (!removed) return { taxes, withholdings, dropped: [] };
	const dependent = (item: InvoiceWithholding) => item.base === 'tax' && item.baseTaxKey === removed.key;
	return { taxes: remaining, withholdings: withholdings.filter((item) => !dependent(item)), dropped: withholdings.filter(dependent) };
}

/** Enter in line `index`: focus the next line, adding one after the last. */
export function nextLine(index: number, count: number): { focus: number; add: boolean } {
	return { focus: index + 1, add: index + 1 === count };
}

const sameFile = (a: File, b: File) => a.name === b.name && a.size === b.size && a.lastModified === b.lastModified;

/** Pending uploads plus the picked files that are not pending yet. */
export function addPendingFiles(pending: File[], files: Iterable<File>): File[] {
	const result = [...pending];
	for (const file of files) if (!result.some((other) => sameFile(other, file))) result.push(file);
	return result;
}

/** A number typed in an amount input, kept within `[0, max]`. */
export function clampAmount(value: number | null | undefined, max: number): number {
	if (value === null || value === undefined || !Number.isFinite(value)) return 0;
	return Math.min(Math.max(value, 0), max);
}

export interface CatalogWithholdingChoice {
	withholding: Withholding;
	on: boolean;
	rate: number;
	/** The invoice copy carries another rate than the catalog now does. */
	changed: boolean;
}

export interface ExtraWithholdingChoice {
	withholding: InvoiceWithholding;
	/** Position in the applied withholdings. */
	index: number;
}

/** Active catalog withholdings to tick, and applied ones no longer in the active catalog. */
export function withholdingChoices(
	catalog: Withholding[],
	applied: InvoiceWithholding[]
): { catalog: CatalogWithholdingChoice[]; extra: ExtraWithholdingChoice[] } {
	const active = catalog.filter((item) => item.active);
	const choices = active.map((withholding) => {
		const found = applied.find((item) => item.withholdingId === withholding.id);
		const rate = found ? found.rate : withholding.rate;
		return { withholding, on: found !== undefined, rate, changed: found !== undefined && Math.abs(rate - withholding.rate) > Number.EPSILON };
	});
	const extra = applied.flatMap((withholding, index) =>
		active.some((item) => item.id !== null && item.id === withholding.withholdingId) ? [] : [{ withholding, index }]
	);
	return { catalog: choices, extra };
}

/** Removes the catalog withholding from the applied ones, or applies it with the catalog values. */
export function toggleWithholding(applied: InvoiceWithholding[], withholding: Withholding, taxes: InvoiceTax[] = []): InvoiceWithholding[] {
	const position = applied.findIndex((item) => item.withholdingId === withholding.id);
	if (position >= 0) return applied.filter((_, i) => i !== position);
	// One on a specific tax needs that tax on the document; without it nothing is applied.
	return withholdingApplicable(withholding, taxes) ? [...applied, toInvoiceWithholding(withholding, taxes)] : applied;
}

/** The i18n key of why a catalog withholding cannot be applied, or null when it can. */
export function withholdingBlockedReason(withholding: Withholding, taxes: InvoiceTax[]): 'editor.withholding_tax_deleted' | 'editor.withholding_tax_missing' | null {
	if (withholdingApplicable(withholding, taxes)) return null;
	return withholding.baseTaxId == null ? 'editor.withholding_tax_deleted' : 'editor.withholding_tax_missing';
}

/** Prefix of every withholding row; the same in every language. */
const WITHHOLDING_PREFIX = 'Ret.';

/** `Ret. {name}`, unless the name already starts with "Ret." (any case). */
export function prefixedWithholdingName(name: string): string {
	const trimmed = name.trim();
	return trimmed.toLowerCase().startsWith(WITHHOLDING_PREFIX.toLowerCase()) ? trimmed : `${WITHHOLDING_PREFIX} ${trimmed}`;
}

/**
 * Name of the tax a withholding on one tax points to: the document's tax line, else the catalog tax
 * (by `baseTaxId`), else the stored key, else `generic` (the word for "tax", empty when not given).
 */
export function baseTaxName(
	withholding: Pick<InvoiceWithholding, 'baseTaxKey'> & { baseTaxId?: number | null },
	taxLines: Pick<InvoiceTax, 'key' | 'name'>[],
	catalog: Pick<Tax, 'id' | 'name'>[] = [],
	generic = ''
): string {
	const line = withholding.baseTaxKey == null ? undefined : taxLines.find((tax) => tax.key === withholding.baseTaxKey)?.name;
	const listed = withholding.baseTaxId == null ? undefined : catalog.find((tax) => tax.id === withholding.baseTaxId)?.name;
	return line || listed || withholding.baseTaxKey || generic;
}

/**
 * Row label of a withholding in the totals: `Ret. ISLR (2 %)`, `... (75 % de impuestos)` on taxes.
 * With a subtrahend in the invoice currency: `Ret. ISLR (3 % − sustraendo $10,00)`; in the rate
 * currency: `Ret. ISLR (3 % − sustraendo Bs 400,00 ≈ $10,00)`.
 */
export function withholdingLabel(
	withholding: Pick<InvoiceWithholding, 'name' | 'rate' | 'base' | 'baseTaxKey' | 'subtrahend' | 'subtrahendCurrencyCode' | 'subtrahendCurrencySymbol' | 'subtrahendKind' | 'subtrahendFactor' | 'taxUnitValue'>,
	t: (key: string, params?: Params) => string,
	invoice?: RateContext & { currencySymbol: string },
	taxLines: Pick<InvoiceTax, 'key' | 'name'>[] = []
): string {
	const taxes = withholding.base === 'taxes';
	const onTax = withholding.base === 'tax';
	const common = { name: prefixedWithholdingName(withholding.name), percent: percent(withholding.rate) };
	const kind = onTax ? 'tax' : taxes ? 'taxes' : '';
	const key = (stem: string) => (kind ? `${stem}_${kind}` : stem);
	const params = onTax ? { ...common, tax: baseTaxName(withholding, taxLines, [], t('totals.base_tax_generic')) } : common;
	if (!invoice || !hasSubtrahend(withholding, invoice.amountsVersion)) return t(key('totals.withholding'), params);
	const effective = effectiveSubtrahend(withholding, invoice.amountsVersion);
	let subtrahend = money(effective.subtrahend as number, effective.symbol ?? effective.code ?? '');
	if (!sameCurrency(effective.code ?? '', invoice.currencyCode)) {
		const converted = subtrahendConverted(withholding, invoice);
		if (converted !== null) subtrahend += ` ≈ ${money(converted, invoice.currencySymbol)}`;
	}
	return t(key('totals.withholding_subtrahend'), { ...params, subtrahend });
}

/**
 * `Sustraendo: U.T. 43,00 × 3 % × 83,3334 = 107,50` for a subtrahend from the U.T.; null for any other
 * kind or while the U.T. is not known.
 */
export function taxUnitFormula(withholding: Parameters<typeof withholdingLabel>[0], version: AmountsVersion, t: (key: string, params?: Params) => string): string | null {
	if (withholding.subtrahendKind !== 'tax_unit_factor') return null;
	const { subtrahend } = effectiveSubtrahend(withholding, version);
	if (subtrahend === null || withholding.taxUnitValue == null || withholding.subtrahendFactor == null) return null;
	return t('editor.subtrahend_tax_unit', {
		unit: amount(withholding.taxUnitValue),
		percent: percent(withholding.rate),
		factor: formatRate(withholding.subtrahendFactor),
		amount: amount(subtrahend)
	});
}

/**
 * Whether the "subtrahend currency unavailable" alert may show. An untouched, empty new invoice stays quiet
 * (its catalog pre-checks the retention); it shows once an item has a description or the currency was changed.
 */
export function subtrahendAlertVisible(items: Pick<InvoiceItem, 'description'>[], currencyCode: string, initialCurrencyCode: string): boolean {
	return items.some((item) => item.description.trim() !== '') || currencyCode !== initialCurrencyCode;
}

export type SaveBlockedReason = 'editor.save_blocked_saving' | 'editor.save_blocked_subtrahend';

/** Why "Save invoice" is disabled, from the very conditions that disable it; null when saving is possible. */
export function saveBlockedReason(invoice: Invoice, saving: boolean): SaveBlockedReason | null {
	if (saving) return 'editor.save_blocked_saving';
	if (withholdingsWithUnavailableCurrency(invoice).length > 0) return 'editor.save_blocked_subtrahend';
	return null;
}

/**
 * Whether the save-blocked reason may be shown: a pristine form stays quiet until the user touched the
 * invoice or tried to save; a save in flight is always shown.
 */
export function saveBlockedReasonShown(reason: SaveBlockedReason | null, touched: boolean, attempted: boolean): boolean {
	if (reason === null) return false;
	return reason === 'editor.save_blocked_saving' || touched || attempted;
}

/** The one-line note total for the phone save bar: the note total, plus the base-currency total of a base note. `invoice` is the priced draft. */
export function liveTotalText(invoice: Invoice, label: string): string {
	const note = `${label} ${money(total(invoice), invoice.currencySymbol)}`;
	if (invoice.amountsIn !== 'base' || !needsExchangeRate(invoice) || !(invoice.exchangeRate > 0)) return note;
	return `${note} · ${money(totalInRateCurrency(invoice), invoice.rateCurrencySymbol)}`;
}

/** The amount shown at the end of an item line: in a base note the base amount first and the converted note amount below it. */
export function lineAmounts(
	item: InvoiceItem,
	options: { amountsVersion: AmountsVersion; noteBase: boolean; symbol: string; noteSymbol: string; exchangeRate: number }
): { primary: string; secondary: string | null } {
	const version = options.amountsVersion;
	if (!options.noteBase) return { primary: money(itemSubtotal(item, version), options.symbol), secondary: null };
	const converted = itemSubtotal({ ...item, unitPrice: convertedUnitPrice(item.baseUnitPrice ?? 0, options.exchangeRate, version) }, version);
	return { primary: money(itemSubtotal({ ...item, unitPrice: item.baseUnitPrice ?? 0 }, version), options.symbol), secondary: `≈ ${money(converted, options.noteSymbol)}` };
}

/** The collapsed one-line summary of a section that applies a list of items (taxes, withholdings). */
export function appliedSummary(labels: string[], keys: { none: string; one: string; many: string }, t: (key: string, params?: Params) => string): string {
	if (labels.length === 0) return t(keys.none);
	return t(labels.length === 1 ? keys.one : keys.many, { list: labels.join(', ') });
}

/** The collapsed summary of the notes: their first words on one line, or `none` when blank. */
export function notesSummary(notes: string, none: string, words = 6): string {
	const parts = notes.split(/\s+/).filter((part) => part !== '');
	if (parts.length === 0) return none;
	return parts.slice(0, words).join(' ') + (parts.length > words ? '…' : '');
}

/** The collapsed summary of the attachments: how many files, plus "PDF by email" when that flag is on. */
export function attachmentsSummary(count: number, attachPdf: boolean, t: (key: string, params?: Params) => string): string {
	const files = count === 0 ? t('editor.summary_attachments_none') : t(count === 1 ? 'editor.summary_attachments_one' : 'editor.summary_attachments_many', { count });
	return attachPdf ? `${files} · ${t('editor.summary_pdf_by_email')}` : files;
}

/**
 * Whether a collapsible editor section is open: always on desktop (no toggle there), else an alert
 * forces it open, then the user's own choice, else whether it holds content.
 */
export function sectionExpanded(state: { desktop: boolean; hasContent: boolean; alert: boolean; choice: boolean | null }): boolean {
	if (state.desktop || state.alert) return true;
	return state.choice ?? state.hasContent;
}

const lineKeys = new WeakMap<object, number>();
let nextLineKey = 0;

/** Key in `EditorState.errors` of a number field of an item; stable while the item lives, whatever its position. */
export function lineErrorKey(item: object, field: 'quantity' | 'price'): string {
	let key = lineKeys.get(item);
	if (key === undefined) {
		key = nextLineKey++;
		lineKeys.set(item, key);
	}
	return `line-${key}-${field}`;
}

/** Whether the key belongs to a number field of an item line. */
export const isLineErrorKey = (key: string): boolean => key.startsWith('line-');

/** The item-line number errors still standing in `errors` (empty messages dropped). */
export function standingLineErrors(errors: Record<string, string | undefined>): Record<string, string> {
	return Object.fromEntries(Object.entries(errors).filter((entry): entry is [string, string] => isLineErrorKey(entry[0]) && Boolean(entry[1])));
}

/** The base currency a note switched to base mode starts with: VES for a USD note, USD for any other, never the note's own. */
export function defaultBaseCurrency(noteCode: string, options: Array<{ code: string }>): string | null {
	const preferred = sameCurrency(noteCode, 'USD') ? 'VES' : 'USD';
	const found = options.find((option) => sameCurrency(option.code, preferred)) ?? options.find((option) => !sameCurrency(option.code, noteCode));
	return found?.code ?? null;
}
