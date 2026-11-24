<script lang="ts">
	import type { HTMLInputAttributes } from 'svelte/elements';

	interface Props extends Omit<HTMLInputAttributes, 'value'> {
		label: string;
		value: string;
		required?: boolean;
	}

	let { label, value = $bindable(), required = false, ...rest }: Props = $props();
	const id = $props.id();
</script>

<div class="field">
	<label class="field-label" for={id}>{label}{#if required}<span class="required" aria-hidden="true">*</span>{/if}</label>
	<input {id} class="input" bind:value {required} {...rest} />
</div>
