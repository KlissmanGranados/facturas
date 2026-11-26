/** What the owner edits: the name that identifies the template plus its subject and body. */
export interface MailTemplateDraft {
	name: string;
	/** Single line; may hold `{{variable}}` placeholders. */
	subject: string;
	/** Plain text; may hold `{{variable}}` placeholders. */
	body: string;
}

/** One of an account's email templates. */
export interface MailTemplate extends MailTemplateDraft {
	id: number;
	/** Exactly one template is the default while the account has any. */
	isDefault: boolean;
}

/** A placeholder the templates may use, with its meaning and an example value. */
export interface MailTemplateVariable {
	name: string;
	description: string;
	example: string;
}

/** A subject and body with the variables replaced. */
export interface MailTemplatePreview {
	subject: string;
	body: string;
}

export const emptyMailTemplateDraft = (): MailTemplateDraft => ({ name: '', subject: '', body: '' });

/** `{{name}}` with optional inner spaces; mirrors the server's rule (the server stays authoritative). */
const PLACEHOLDER = /\{\{\s*([A-Za-z0-9_]+)\s*\}\}/g;

/** The distinct variable names used by `text`, in order of first appearance. */
export function templateVariablesIn(text: string): string[] {
	const names: string[] = [];
	for (const match of text.matchAll(PLACEHOLDER)) if (!names.includes(match[1])) names.push(match[1]);
	return names;
}

/** The names used by `text` that are not in the catalog (`catalog` holds the known names). */
export function unknownVariables(text: string, catalog: readonly string[]): string[] {
	return templateVariablesIn(text).filter((name) => !catalog.includes(name));
}

/** The distinct unknown names across the subject and the body. */
export function unknownInDraft(draft: Pick<MailTemplateDraft, 'subject' | 'body'>, catalog: readonly string[]): string[] {
	return [...new Set([...unknownVariables(draft.subject, catalog), ...unknownVariables(draft.body, catalog)])];
}

/** `text` with `{{name}}` replacing the selection `[start, end)`; `cursor` lands right after it. */
export function insertVariable(text: string, start: number, end: number, name: string): { text: string; cursor: number } {
	const token = `{{${name}}}`;
	const from = Math.max(0, Math.min(start, text.length));
	const to = Math.max(from, Math.min(end, text.length));
	return { text: text.slice(0, from) + token + text.slice(to), cursor: from + token.length };
}

/** Default first, then by name; the input is left untouched. */
export function sortTemplates(templates: readonly MailTemplate[]): MailTemplate[] {
	return [...templates].sort((a, b) => Number(b.isDefault) - Number(a.isDefault) || a.name.localeCompare(b.name));
}

/** `none`: the generic text; `single`: send with that template; `choose`: ask. */
export type TemplateChoiceMode = 'none' | 'single' | 'choose';

export interface TemplateChoice {
	mode: TemplateChoiceMode;
	/** The template to send with (the preselection when choosing); null without templates. */
	templateId: number | null;
	options: MailTemplate[];
}

/**
 * Which template a manual send uses: none (generic text) or the only one directly,
 * otherwise the user picks, starting from the invoice's template, else the default.
 */
export function templateChoice(templates: readonly MailTemplate[], invoice: { emailTemplateId: number | null }): TemplateChoice {
	const options = sortTemplates(templates);
	if (options.length === 0) return { mode: 'none', templateId: null, options };
	if (options.length === 1) return { mode: 'single', templateId: options[0].id, options };
	const own = options.find((item) => item.id === invoice.emailTemplateId);
	const preselected = own ?? options.find((item) => item.isDefault) ?? options[0];
	return { mode: 'choose', templateId: preselected.id, options };
}

/** The recurring form's "mail template" select: only worth showing with 2+ templates. */
export function recurringTemplateChoice(templates: readonly MailTemplate[]): { visible: boolean; defaultName: string | null; options: MailTemplate[] } {
	const options = sortTemplates(templates);
	return { visible: options.length >= 2, defaultName: options.find((item) => item.isDefault)?.name ?? null, options };
}

export function templateName(templates: readonly MailTemplate[], id: number | null): string | null {
	return id === null ? null : (templates.find((item) => item.id === id)?.name ?? null);
}

/** The server rejects a nameless or subjectless template, and names outside the catalog. */
export function isMailTemplateValid(draft: MailTemplateDraft, catalog: readonly string[]): boolean {
	return draft.name.trim() !== '' && draft.subject.trim() !== '' && unknownInDraft(draft, catalog).length === 0;
}

export const sameMailTemplate = (a: MailTemplateDraft, b: MailTemplateDraft): boolean => a.name === b.name && a.subject === b.subject && a.body === b.body;
