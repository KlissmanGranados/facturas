<script lang="ts">
	import type { HTMLInputAttributes } from 'svelte/elements';

	interface Props extends Omit<HTMLInputAttributes, 'value'> {
		label: string;
		value: string;
		required?: boolean;
		/** Renders a textarea of `rows` lines instead of a single-line input. */
		multiline?: boolean;
		rows?: number;
		/** Validation message: marks the field `aria-invalid`, links the message with `aria-describedby` and clears itself when the user types. */
		error?: string;
	}

	let { label, value = $bindable(), required = false, multiline = false, rows = 3, error = $bindable(), ...rest }: Props = $props();
	const id = $props.id();
	const invalid = $derived(error ? 'true' : rest['aria-invalid']);
	const errorId = $derived(`${id}-error`);
	const describedBy = $derived([rest['aria-describedby'], error ? errorId : undefined].filter(Boolean).join(' ') || undefined);

	function clear(event: Event & { currentTarget: HTMLInputElement | HTMLTextAreaElement }) {
		error = undefined;
		if (!multiline) (rest.oninput as ((event: Event) => void) | null | undefined)?.(event);
	}
</script>

<div class="field">
	<label class="field-label" for={id}>{label}{#if required}<span class="required" aria-hidden="true">*</span>{/if}</label>
	{#if multiline}
		<textarea
			{id}
			class="textarea"
			bind:value
			{required}
			{rows}
			placeholder={rest.placeholder}
			maxlength={rest.maxlength}
			aria-invalid={invalid}
			aria-describedby={describedBy}
			oninput={clear}
		></textarea>
	{:else}
		<input {id} class="input" bind:value {required} {...rest} aria-invalid={invalid} aria-describedby={describedBy} oninput={clear} />
	{/if}
	{#if error}<p id={errorId} class="field-error">{error}</p>{/if}
</div>
