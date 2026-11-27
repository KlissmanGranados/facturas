import type { SecurityAnswer } from './export-request.ts';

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
 * candidate; the longest match wins when one question contains another.
 */
export function findAnswer(shownText: string, answers: SecurityAnswer[]): string | undefined {
	const shown = normalizeText(shownText);
	let best: { length: number; answer: string } | undefined;
	for (const entry of answers) {
		const question = normalizeText(entry.question);
		if (question !== '' && shown.includes(question) && question.length > (best?.length ?? 0)) {
			best = { length: question.length, answer: entry.answer };
		}
	}
	return best?.answer;
}
