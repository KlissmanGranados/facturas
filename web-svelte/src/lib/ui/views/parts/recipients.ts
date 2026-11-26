import type { Params } from '#lib/i18n/catalog';

type Translate = (key: string, params?: Params) => string;

/** "CC: a, b" / "BCC: c" lines of the send confirmation; none when both lists are empty. */
export function emailRecipientLines(cc: readonly string[], bcc: readonly string[], translate: Translate): string[] {
	const lines: string[] = [];
	if (cc.length > 0) lines.push(translate('invoice_email.confirm_cc', { list: cc.join(', ') }));
	if (bcc.length > 0) lines.push(translate('invoice_email.confirm_bcc', { list: bcc.join(', ') }));
	return lines;
}
