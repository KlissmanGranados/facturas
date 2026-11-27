// Port of the backend's `parse_ves_amount` (backend/src/domain/statement.rs),
// shared by every bank whose statements write amounts the Venezuelan way.

// Rust's `char::is_whitespace` (Unicode White_Space). JS `trim` differs
// (it also strips the BOM), so the set is spelled out.
export const WS = '\\t\\n\\v\\f\\r \\u0085\\u00a0\\u1680\\u2000-\\u200a\\u2028\\u2029\\u202f\\u205f\\u3000';
const LEADING_WS = new RegExp(`^[${WS}]+`);
const TRAILING_WS = new RegExp(`[${WS}]+$`);

/** Rust's `str::trim`. */
export const trim = (value: string): string => value.replace(LEADING_WS, '').replace(TRAILING_WS, '');

const DIGITS = /^\d+$/;
const FRACTION_DIGITS = 2;

/**
 * Cents of an amount written the Venezuelan way (`-1.234,56`, `+0,00`,
 * `1234,50`) or with a dot decimal (`0.00`). Exactly two decimals are
 * required, so `1.234` (a thousands group) is rejected as ambiguous.
 * Undefined when the text is not an amount. Values beyond 2^53 cents are
 * refused (the backend allows up to 2^63).
 */
export function parseVesAmount(input: string): number | undefined {
	const raw = trim(input);
	if (raw === '') {
		return undefined;
	}
	let negative = false;
	let unsigned = raw;
	if (raw[0] === '-') {
		negative = true;
		unsigned = raw.slice(1);
	} else if (raw[0] === '+') {
		unsigned = raw.slice(1);
	}
	let integer: string;
	let fraction: string;
	const comma = unsigned.lastIndexOf(',');
	if (comma >= 0) {
		integer = unsigned.slice(0, comma);
		fraction = unsigned.slice(comma + 1);
	} else {
		const dot = unsigned.lastIndexOf('.');
		if (dot < 0 || unsigned.slice(0, dot).includes('.')) {
			return undefined;
		}
		integer = unsigned.slice(0, dot);
		fraction = unsigned.slice(dot + 1);
	}
	if (fraction.length !== FRACTION_DIGITS || !DIGITS.test(fraction)) {
		return undefined;
	}
	const [first, ...rest] = integer.split('.');
	const groupedOk = rest.every((group) => group.length === 3) && (rest.length === 0 || (first.length >= 1 && first.length <= 3));
	if (!groupedOk || ![first, ...rest].every((group) => DIGITS.test(group))) {
		return undefined;
	}
	const cents = Number([first, ...rest].join('') + fraction);
	if (!Number.isSafeInteger(cents)) {
		return undefined;
	}
	return negative ? 0 - cents || 0 : cents;
}
