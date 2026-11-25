/** An automatic exchange-rate suggestion, or the reason there is none. */
export type RateSuggestion =
	| { available: true; rate: number; source: string; sourceUrl: string; fetchedAt: string; ageSeconds?: number; stale?: boolean }
	| { available: false; reason: string };

export const RATE_UNAVAILABLE: RateSuggestion = { available: false, reason: 'source_unavailable' };

export const RATE_AGE_TICK_MS = 30_000;

const MINUTE = 60;
const HOUR = 3600;
const DAY = 86_400;

/** i18n key and params for "how long ago the rate was updated". */
export function formatRateAge(seconds: number): { key: string; params: { n: number } } {
	const age = Number.isFinite(seconds) && seconds > 0 ? seconds : 0;
	if (age < MINUTE) return { key: 'editor.rate_age_now', params: { n: 0 } };
	if (age < HOUR) return { key: 'editor.rate_age_minutes', params: { n: Math.floor(age / MINUTE) } };
	if (age < DAY) return { key: 'editor.rate_age_hours', params: { n: Math.floor(age / HOUR) } };
	return { key: 'editor.rate_age_days', params: { n: Math.floor(age / DAY) } };
}
