<script lang="ts">
	import { tick } from 'svelte';
	import type { HTMLInputAttributes } from 'svelte/elements';
	import { formatNumber, parseLocaleNumber } from '#lib/domain';
	import { locale } from '#lib/i18n/index.svelte';
	import { clampAmount } from './rules';

	interface Props extends Omit<HTMLInputAttributes, 'value' | 'type' | 'min' | 'max' | 'step'> {
		/** Bindable amount, always within `[0, max]`; null (an unset price) shows an empty field until typed in. */
		value: number | null | undefined;
		max: number;
		/** Kept for the callers' precision hint; a text field has no native step, values are only range-checked. */
		step?: string;
	}

	/**
	 * Text field for amounts in the app locale: `1.077,75` while idle, the editable
	 * number (no thousands groups) while focused. Comma or dot is accepted as the
	 * decimal separator. The field may be empty while typing (the value keeps its last
	 * number), a typed amount is kept within range at once and an empty field becomes 0
	 * when it is left. Unlike `type="number"` the mouse wheel never changes it.
	 */
	let { value = $bindable(), max, step: _step, ...rest }: Props = $props();

	let focused = $state(false);
	let raw = $state('');

	/** The number as typed back: locale decimal separator, no thousands groups. */
	function editable(amount: number | null | undefined): string {
		const text = formatNumber(amount, locale());
		return locale() === 'es' ? text.replaceAll('.', '') : text.replaceAll(',', '');
	}

	let input: HTMLInputElement | undefined = $state();

	async function onfocus() {
		raw = editable(value);
		focused = true;
		// The text is swapped on render, which drops the browser's select-all on Tab: select it again so typing replaces the value.
		await tick();
		if (input && document.activeElement === input) input.select();
	}

	function oninput(event: Event & { currentTarget: HTMLInputElement }) {
		raw = event.currentTarget.value;
		const parsed = parseLocaleNumber(raw, locale());
		if (parsed !== null) value = clampAmount(parsed, max);
	}

	function onblur() {
		const parsed = parseLocaleNumber(raw, locale());
		focused = false;
		// An unset price left empty stays unset; any other empty or invalid field becomes 0.
		if (parsed === null && (value ?? null) === null && raw.trim() === '') return;
		value = clampAmount(parsed ?? 0, max);
	}
</script>

<input
	bind:this={input}
	type="text"
	inputmode="decimal"
	autocomplete="off"
	{...rest}
	value={focused ? raw : formatNumber(value, locale())}
	{onfocus}
	{oninput}
	{onblur}
/>
