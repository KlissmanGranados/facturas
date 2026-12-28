import { money, PRESET_CURRENCIES } from '#lib/domain';

/** Cents with the symbol of their currency (`$1.234,50`, `Bs. 10,00`); an unknown currency shows its code. */
export function pocketMoney(cents: number, currencyCode: string): string {
	const symbol = PRESET_CURRENCIES.find(([code]) => code === currencyCode)?.[1] ?? currencyCode;
	return money(cents / 100, symbol);
}

/** A movement with its sign first: `+$50,00` for funds added, `-$20,00` for funds withdrawn. */
export function signedPocketMoney(cents: number, currencyCode: string): string {
	return `${cents < 0 ? '-' : '+'}${pocketMoney(Math.abs(cents), currencyCode)}`;
}
