<script lang="ts">
	import { tick } from 'svelte';
	import type { HTMLInputAttributes } from 'svelte/elements';
	import { formatNumber, parseLocaleNumber } from '#lib/domain';
	import { locale, t } from '#lib/i18n/index.svelte';
	import { clampAmount } from './rules';

	interface Props extends Omit<HTMLInputAttributes, 'value' | 'type' | 'min' | 'max' | 'step'> {
		/** Bindable amount, always within `[0, max]`; null (an unset price) shows an empty field until typed in. */
		value: number | null | undefined;
		max: number;
		/** Kept for the callers' precision hint; a text field has no native step, values are only range-checked. */
		step?: string;
		/** The value must be greater than zero (a quantity). */
		positive?: boolean;
		/** Message of the typed text when it is not an acceptable amount; empty when it is. Bind it to show the message next to the field. */
		error?: string | undefined;
		/** Id of the element showing `error`, linked with `aria-describedby`. */
		errorId?: string;
	}

	/**
	 * Text field for amounts in the app locale: `1.077,75` while idle, the editable
	 * number (no thousands groups) while focused. Comma or dot is accepted as the
	 * decimal separator. The field may be empty while typing (the value keeps its last
	 * number), a typed amount is kept within range at once and an empty field becomes 0
	 * when it is left. Text that is not a number, or is negative, is never corrected: it stays as typed
	 * with an `error` until fixed. Unlike `type="number"` the mouse wheel never changes it.
	 */
	let { value = $bindable(), max, step: _step, positive = false, error = $bindable(), errorId, ...rest }: Props = $props();

	let focused = $state(false);
	let raw = $state('');
	/** The text is shown as typed (not reformatted) while it is not an acceptable amount. */
	let kept = $state(false);

	/** The message for a typed amount, or '' when it is acceptable. */
	function problem(parsed: number | null, text: string): string {
		if (text.trim() === '') return '';
		if (parsed === null) return t('editor.err_number_invalid');
		if (parsed < 0) return t('editor.err_number_negative');
		return positive && parsed === 0 ? t('editor.err_quantity_positive') : '';
	}

	/** The number as typed back: locale decimal separator, no thousands groups. */
	function editable(amount: number | null | undefined): string {
		const text = formatNumber(amount, locale());
		return locale() === 'es' ? text.replaceAll('.', '') : text.replaceAll(',', '');
	}

	let input: HTMLInputElement | undefined = $state();

	async function onfocus() {
		if (!(kept && error)) raw = editable(value);
		focused = true;
		// The text is swapped on render, which drops the browser's select-all on Tab: select it again so typing replaces the value.
		await tick();
		if (input && document.activeElement === input) input.select();
	}

	function oninput(event: Event & { currentTarget: HTMLInputElement }) {
		raw = event.currentTarget.value;
		const parsed = parseLocaleNumber(raw, locale());
		error = problem(parsed, raw);
		kept = error !== '';
		if (parsed !== null && parsed >= 0) value = clampAmount(parsed, max);
	}

	function onblur() {
		const parsed = parseLocaleNumber(raw, locale());
		focused = false;
		if (kept && error && raw.trim() !== '') return;
		// An unset price left empty stays unset; any other empty field becomes 0.
		if (parsed === null && (value ?? null) === null && raw.trim() === '') return;
		value = clampAmount(parsed ?? 0, max);
		kept = false;
		error = positive && value === 0 ? t('editor.err_quantity_positive') : '';
	}
</script>

<input
	bind:this={input}
	type="text"
	inputmode="decimal"
	autocomplete="off"
	{...rest}
	value={focused || (kept && error) ? raw : formatNumber(value, locale())}
	aria-invalid={error ? 'true' : undefined}
	aria-describedby={error ? errorId : undefined}
	{onfocus}
	{oninput}
	{onblur}
/>
