<script lang="ts">
	import type { HTMLInputAttributes } from 'svelte/elements';
	import { clampAmount } from './rules';

	interface Props extends Omit<HTMLInputAttributes, 'value' | 'type' | 'min' | 'max'> {
		/** Bindable amount, always within `[0, max]`; null (an unset price) shows an empty field until typed in. */
		value: number | null | undefined;
		max: number;
	}

	/**
	 * Number input for amounts: the field may be empty while typing (the value
	 * keeps its last number), a typed amount is kept within range at once and
	 * an empty field becomes 0 when it is left.
	 */
	let { value = $bindable(), max, ...rest }: Props = $props();
	let input: HTMLInputElement | undefined = $state();

	$effect(() => {
		const current = value ?? null;
		if (input && (current ?? NaN) !== input.valueAsNumber && !(current === null && input.value === '')) input.value = current === null ? '' : String(current);
	});

	function oninput() {
		if (input && Number.isFinite(input.valueAsNumber)) value = clampAmount(input.valueAsNumber, max);
	}

	function onchange() {
		if (!input) return;
		if ((value ?? null) === null && !Number.isFinite(input.valueAsNumber)) return;
		value = clampAmount(Number.isFinite(input.valueAsNumber) ? input.valueAsNumber : 0, max);
		input.value = String(value);
	}
</script>

<input bind:this={input} type="number" min="0" {max} {...rest} {oninput} {onchange} />
