const CENTS = 100;

/** Rounds to cents, half away from zero like the desktop client. */
export function roundMoney(value: number): number {
	const rounded = (Math.sign(value) * Math.round(Math.abs(value) * CENTS)) / CENTS;
	return rounded === 0 ? 0 : rounded;
}
