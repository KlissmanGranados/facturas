const CENTS = 100;

/**
 * Which rounding rule computed the amounts of an invoice (the server's `amounts_version`). An invoice keeps the rule it was
 * created or last edited with, so what an issued invoice shows never changes when the rule of the newer ones does. Every
 * amount of an invoice is computed through its version: there is no rounding function that does not take one.
 */
export type AmountsVersion = 1 | 2;

/** The version of every invoice created or edited now: what the editor previews, because saving stores it. */
export const CURRENT_AMOUNTS_VERSION: AmountsVersion = 2;

/**
 * An invoice answer's `amounts_version` as a version. A missing value is an older server, whose invoices were all computed
 * by version 1. A value this client does not know is read as the newest version it knows: a newer server has changed the
 * rule again, and the newest rule here is the closest to it. No such value exists today (the server writes only 1 and 2);
 * this is an assumption, not a contract.
 */
export function parseAmountsVersion(value: number | null | undefined): AmountsVersion {
	if (value == null) return 1;
	return value === 1 ? 1 : CURRENT_AMOUNTS_VERSION;
}

/** Half away from zero, like Rust's `f64::round`; keeps the sign of a zero (`-0.4` gives `-0`). */
const halfAwayFromZero = (value: number): number => Math.sign(value) * Math.round(Math.abs(value));

/** Version 1, the original rule, equal bit for bit to the server's: `round(value * 100) / 100`. Do not edit. */
export function roundV1(value: number): number {
	return halfAwayFromZero(value * CENTS) / CENTS;
}

/** Largest magnitude, in cents, at which version 2 applies its tolerance (2^34); above it version 2 is version 1. */
const V2_LIMIT_CENTS = 17_179_869_184;
/** Version 2's relative tolerance, 2^-49: the largest error the product or quotient of two-decimal amounts can carry. */
const V2_TOLERANCE = 1.7763568394002505e-15;

/**
 * Version 2: version 1 with the half-cent threshold lowered by a tolerance that covers the error of the double product or
 * quotient, so an exact decimal half cent rounds away from zero (`2.90 * 5 / 100` gives 0.15). The same sequence of
 * IEEE-754 double operations as the server's `round_v2` (backend/src/domain/money.rs), step by step, with nothing but
 * `*`, `/`, `-`, `+`, comparisons, `Math.trunc` and `Math.abs`.
 */
export function roundV2(value: number): number {
	return roundV2Near(value, value);
}

/**
 * Version 2 of a value that came from operands larger than itself (a difference of two near-equal amounts carries the
 * error of its operands, not of its own size): `magnitude` is the largest of those operands, and the tolerance and the
 * 2^34 limit are taken on the larger of `|value * 100|` and `|magnitude * 100|`. `roundV2(value)` is this with the value as
 * its own magnitude. The comparison is a plain `>`, never `Math.max`, which returns NaN where Rust's `max` ignores it.
 */
export function roundV2Near(value: number, magnitude: number): number {
	// 1. scaled = value * 100; reach = the larger of |scaled| and |magnitude * 100|.
	const scaled = value * CENTS;
	let reach = Math.abs(scaled);
	const other = Math.abs(magnitude * CENTS);
	if (other > reach) reach = other;
	// 2. Above 2^34 cents it is version 1's expression (which returns an infinity as it is).
	if (reach > V2_LIMIT_CENTS) return halfAwayFromZero(scaled) / CENTS;
	// 3. whole = trunc(scaled), toward zero (keeps the sign of a zero).
	const whole = Math.trunc(scaled);
	// 4. fraction = |scaled - whole| (exact).
	const fraction = Math.abs(scaled - whole);
	// 5. threshold = 0.5 - reach * 2^-49.
	const threshold = 0.5 - reach * V2_TOLERANCE;
	// 6. A fraction at or above it takes the magnitude up (false when scaled is NaN); otherwise cents = whole.
	let cents = whole;
	if (fraction >= threshold) cents = scaled < 0 ? whole - 1 : whole + 1;
	// 7. cents / 100.
	return cents / CENTS;
}

/** Rounds to cents with the rule of `version`. */
export function roundMoney(version: AmountsVersion, value: number): number {
	return version === 1 ? roundV1(value) : roundV2(value);
}

/** Rounds to cents with the rule of `version` a value computed from operands up to `magnitude` (version 1 ignores it). */
export function roundMoneyNear(version: AmountsVersion, value: number, magnitude: number): number {
	return version === 1 ? roundV1(value) : roundV2Near(value, magnitude);
}

/**
 * Rounds a sum of amounts that are already whole cents (the display totals across invoices). Such a sum is a whole number
 * of cents up to the error of the additions, nowhere near a half cent, so both versions give the same figure; it uses
 * version 1, like the server's `round_sum`.
 */
export function roundSum(value: number): number {
	return roundV1(value);
}
