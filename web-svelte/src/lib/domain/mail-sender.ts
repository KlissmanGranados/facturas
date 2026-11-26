import { emptySmtp, isSmtpValid, sameSmtp, type SmtpSettings } from './smtp';

/** What the owner edits: the SMTP settings plus the name that identifies the sender. */
export interface MailSenderDraft extends SmtpSettings {
	name: string;
}

/** One of an account's outgoing mailboxes. */
export interface MailSender extends MailSenderDraft {
	id: number;
	/** Exactly one sender is the default while the account has any. */
	isDefault: boolean;
}

export interface MailSenderList {
	senders: MailSender[];
	/** Whether the server has a Microsoft client id configured. */
	microsoftAvailable: boolean;
}

export const emptyMailSenderDraft = (): MailSenderDraft => ({ ...emptySmtp(), name: '' });

/** Default first, then by name; the input is left untouched. */
export function sortSenders(senders: readonly MailSender[]): MailSender[] {
	return [...senders].sort((a, b) => Number(b.isDefault) - Number(a.isDefault) || a.name.localeCompare(b.name));
}

/** `none`: use the server fallback; `single`: send with that sender; `choose`: ask. */
export type SenderChoiceMode = 'none' | 'single' | 'choose';

export interface SenderChoice {
	mode: SenderChoiceMode;
	/** The sender to send with (the preselection when choosing); null without senders. */
	senderId: number | null;
	options: MailSender[];
}

/**
 * Which sender a manual send uses: none or the only one directly, otherwise
 * the user picks, starting from the invoice's template sender, else the default.
 */
export function senderChoice(senders: readonly MailSender[], invoice: { emailSenderId: number | null }): SenderChoice {
	const options = sortSenders(senders);
	if (options.length === 0) return { mode: 'none', senderId: null, options };
	if (options.length === 1) return { mode: 'single', senderId: options[0].id, options };
	const template = options.find((item) => item.id === invoice.emailSenderId);
	const preselected = template ?? options.find((item) => item.isDefault) ?? options[0];
	return { mode: 'choose', senderId: preselected.id, options };
}

/** The template form's "send from" select: only worth showing with 2+ senders. */
export function templateSenderChoice(senders: readonly MailSender[]): { visible: boolean; defaultName: string | null; options: MailSender[] } {
	const options = sortSenders(senders);
	return { visible: options.length >= 2, defaultName: options.find((item) => item.isDefault)?.name ?? null, options };
}

export type SenderBadge = 'default' | 'reconnect_required' | 'disabled';

export function senderBadges(sender: MailSender): SenderBadge[] {
	const badges: SenderBadge[] = [];
	if (sender.isDefault) badges.push('default');
	if (sender.oauthStatus === 'reconnect_required') badges.push('reconnect_required');
	if (!sender.enabled) badges.push('disabled');
	return badges;
}

/** A connected Microsoft mailbox, or the plain from address. */
export function senderIdentity(sender: MailSender): { kind: 'connected' | 'from'; email: string } {
	const connected = sender.authMethod === 'microsoft' ? (sender.oauthEmail ?? sender.fromEmail) : '';
	return connected !== '' ? { kind: 'connected', email: connected } : { kind: 'from', email: sender.fromEmail };
}

export function senderName(senders: readonly MailSender[], id: number | null): string | null {
	return id === null ? null : (senders.find((item) => item.id === id)?.name ?? null);
}

export const hasMailSenderName = (draft: Pick<MailSenderDraft, 'name'>): boolean => draft.name.trim() !== '';

/** The server rejects a nameless sender (`mail_sender.name_required`) besides the SMTP rules. */
export const isMailSenderValid = (draft: MailSenderDraft): boolean => hasMailSenderName(draft) && isSmtpValid(draft);

export const sameMailSender = (a: MailSenderDraft, b: MailSenderDraft): boolean => a.name === b.name && sameSmtp(a, b);
