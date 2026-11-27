<script lang="ts">
	import type { HTMLInputAttributes } from 'svelte/elements';

	interface Props extends Omit<HTMLInputAttributes, 'value'> {
		label: string;
		value: string;
		required?: boolean;
		/** Renders a textarea of `rows` lines instead of a single-line input. */
		multiline?: boolean;
		rows?: number;
	}

	let { label, value = $bindable(), required = false, multiline = false, rows = 3, ...rest }: Props = $props();
	const id = $props.id();
</script>

<div class="field">
	<label class="field-label" for={id}>{label}{#if required}<span class="required" aria-hidden="true">*</span>{/if}</label>
	{#if multiline}
		<textarea {id} class="textarea" bind:value {required} {rows} placeholder={rest.placeholder} maxlength={rest.maxlength}></textarea>
	{:else}
		<input {id} class="input" bind:value {required} {...rest} />
	{/if}
</div>
