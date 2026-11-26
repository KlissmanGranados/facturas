import { isPlausibleEmail } from './client';

/** Mirrors the backend limit per CC / BCC list. */
export const MAX_RECIPIENTS = 10;

export interface ParsedRecipients {
	/** Valid, deduplicated addresses in typed order. */
	list: string[];
	/** Entries that are not plausible emails. */
	invalid: string[];
	/** More than {@link MAX_RECIPIENTS} addresses. */
	tooMany: boolean;
}

/** Splits free text on commas, semicolons, whitespace and newlines; dedupes case-insensitively. */
export function parseRecipients(text: string): ParsedRecipients {
	const seen = new Set<string>();
	const list: string[] = [];
	const invalid: string[] = [];
	for (const entry of text.split(/[\s,;]+/)) {
		if (entry === '') continue;
		const key = entry.toLowerCase();
		if (seen.has(key)) continue;
		seen.add(key);
		if (isPlausibleEmail(entry)) list.push(entry);
		else invalid.push(entry);
	}
	return { list, invalid, tooMany: list.length + invalid.length > MAX_RECIPIENTS };
}

/** True when the text can be sent as a recipients list. */
export const recipientsValid = (text: string): boolean => {
	const parsed = parseRecipients(text);
	return parsed.invalid.length === 0 && !parsed.tooMany;
};
