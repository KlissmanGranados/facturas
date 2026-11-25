/** An automatic exchange-rate suggestion, or the reason there is none. */
export type RateSuggestion =
	| { available: true; rate: number; source: string; sourceUrl: string; fetchedAt: string }
	| { available: false; reason: string };

export const RATE_UNAVAILABLE: RateSuggestion = { available: false, reason: 'source_unavailable' };
