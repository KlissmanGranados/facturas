import type { SecurityAnswer } from './export-request.ts';

/** Question token that matches any security question when no specific one matches. */
export const WILDCARD_QUESTION = '*';

/** Lowercase, no accents, no punctuation, single spaces. */
export function normalizeText(text: string): string {
	return text
		.normalize('NFD')
		.replace(/\p{Diacritic}/gu, '')
		.toLowerCase()
		.replace(/[^a-z0-9ñ ]+/g, ' ')
		.replace(/\s+/g, ' ')
		.trim();
}

/**
 * Finds the stored answer whose question appears in the text the bank shows.
 * Banks pick questions at random from the user's set, so every stored one is a
 * candidate; the longest match wins when one question contains another. If no
 * specific question matches, falls back to a wildcard (`*`) answer when present.
 */
export function findAnswer(shownText: string, answers: SecurityAnswer[]): string | undefined {
	const shown = normalizeText(shownText);
	if (shown === '') {
		return undefined;
	}
	let best: { length: number; answer: string } | undefined;
	let fallback: string | undefined;
	for (const entry of answers) {
		if (entry.question.trim() === WILDCARD_QUESTION) {
			fallback ??= entry.answer;
			continue;
		}
		const question = normalizeText(entry.question);
		if (question !== '' && shown.includes(question) && question.length > (best?.length ?? 0)) {
			best = { length: question.length, answer: entry.answer };
		}
	}
	return best?.answer ?? fallback;
}
