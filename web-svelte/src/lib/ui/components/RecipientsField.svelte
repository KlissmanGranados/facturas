<script lang="ts">
	import { MAX_RECIPIENTS, parseRecipients } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';

	interface Props {
		label: string;
		/** Every typed address (valid ones and not), deduplicated; validate with `recipientsValid`. */
		value: string[];
		disabled?: boolean;
	}

	let { label, value = $bindable(), disabled = false }: Props = $props();
	const id = $props.id();
	// Local text: the field is typed in; only the list goes back to the owner.
	let text = $state(value.join(', '));
	const parsed = $derived(parseRecipients(text));

	function input() {
		value = [...parsed.list, ...parsed.invalid];
	}
</script>

<div class="field">
	<label class="field-label" for={id}>{label}</label>
	<textarea
		{id}
		class="textarea"
		rows="2"
		bind:value={text}
		oninput={input}
		{disabled}
		autocomplete="off"
		spellcheck="false"
		aria-invalid={parsed.invalid.length > 0 || parsed.tooMany}
		aria-describedby="{id}-hint"
	></textarea>
	<div id="{id}-hint" class="muted small" aria-live="polite">
		{#if parsed.invalid.length > 0}
			<span class="error-text">{t('recipients.invalid', { list: parsed.invalid.join(', ') })}</span>
		{:else if parsed.tooMany}
			<span class="error-text">{t('recipients.too_many', { max: MAX_RECIPIENTS })}</span>
		{:else}
			{t('recipients.hint')}
		{/if}
	</div>
</div>
