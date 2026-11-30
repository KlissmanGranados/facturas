<script lang="ts">
	import { t } from '#lib/i18n/index.svelte';
	import Icon from './Icon.svelte';
	import { dateIssue, formatIsoDate, maskDateInput, parseDisplayDate } from './date-field';

	interface Props {
		/** ISO `yyyy-mm-dd` or '' — the same contract as a native date input. */
		value: string;
		id?: string;
		name?: string;
		label?: string;
		required?: boolean;
		min?: string;
		max?: string;
		disabled?: boolean;
		oninput?: (value: string) => void;
		onchange?: (value: string) => void;
	}

	let { value = $bindable(''), id, name, label, required = false, min, max, disabled = false, oninput, onchange }: Props = $props();
	const fallbackId = $props.id();
	const inputId = $derived(id ?? fallbackId);
	const errorId = $derived(`${inputId}-error`);

	let text = $state('');
	let touched = $state(false);
	let picker: HTMLInputElement | undefined = $state();

	// Show what the caller set; typing owns the text until the bound value stops matching it.
	$effect(() => {
		if (value !== (parseDisplayDate(text) ?? '')) text = formatIsoDate(value);
	});

	const issue = $derived(touched ? dateIssue(text, { required, min, max }) : null);
	const message = $derived(
		issue === 'required' ? t('date.required') : issue === 'range' ? t('date.out_of_range') : issue === 'invalid' ? t('date.invalid') : ''
	);

	function commit(next: string) {
		const iso = dateIssue(next, { min, max }) === null ? (parseDisplayDate(next) ?? '') : '';
		if (iso !== value) value = iso;
		return iso;
	}

	function handleInput(event: Event & { currentTarget: HTMLInputElement }) {
		const input = event.currentTarget;
		text = maskDateInput(input.value);
		input.value = text;
		const iso = commit(text);
		oninput?.(iso);
	}

	function handleChange() {
		touched = true;
		const iso = commit(text);
		onchange?.(iso);
	}

	function pick(event: Event & { currentTarget: HTMLInputElement }) {
		const iso = event.currentTarget.value;
		text = formatIsoDate(iso);
		touched = true;
		const committed = commit(text);
		oninput?.(committed);
		onchange?.(committed);
	}

	function openPicker() {
		if (!picker) return;
		picker.value = value;
		try {
			picker.showPicker();
		} catch {
			picker.focus();
		}
	}
</script>

<div class="field date-field">
	{#if label}
		<label class="field-label" for={inputId}>{label}{#if required}<span class="required" aria-hidden="true">*</span>{/if}</label>
	{/if}
	<div class="date-field-box">
		<input
			id={inputId}
			{name}
			class="input"
			type="text"
			inputmode="numeric"
			autocomplete="off"
			maxlength="10"
			placeholder={t('date.placeholder')}
			{required}
			{disabled}
			aria-invalid={issue ? 'true' : undefined}
			aria-describedby={issue ? errorId : undefined}
			value={text}
			oninput={handleInput}
			onchange={handleChange}
			onblur={() => (touched = true)}
		/>
		<button type="button" class="date-field-open" {disabled} aria-label={t('date.open_calendar')} title={t('date.open_calendar')} onclick={openPicker}><Icon name="calendar" /></button>
		<input bind:this={picker} class="date-field-native" type="date" tabindex="-1" aria-hidden="true" {min} {max} {disabled} onchange={pick} />
	</div>
	{#if message}
		<p id={errorId} class="date-field-error" role="alert">{message}</p>
	{/if}
</div>

<style>
	/* One control: the calendar button sits inside the input box, at its right end. */
	.date-field-box {
		position: relative;
		display: flex;
	}
	.date-field-box :global(.input) {
		padding-right: 40px;
	}
	.date-field-open {
		position: absolute;
		top: 0;
		right: 0;
		bottom: 0;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 36px;
		padding: 0;
		border: 0;
		border-radius: 0 var(--radius-sm) var(--radius-sm) 0;
		background: none;
		color: var(--text-muted);
		cursor: pointer;
	}
	.date-field-open:hover:not(:disabled) {
		color: var(--text);
		background: var(--surface-alt);
	}
	.date-field-open:disabled {
		cursor: not-allowed;
		opacity: 0.5;
	}
	@media (pointer: coarse) {
		.date-field-box :global(.input) {
			padding-right: 48px;
		}
		.date-field-open {
			width: 44px;
			min-height: 44px;
		}
	}
	.date-field-native {
		position: absolute;
		right: 0;
		bottom: 0;
		width: 1px;
		height: 1px;
		opacity: 0;
		pointer-events: none;
		border: 0;
		padding: 0;
	}
	.date-field-error {
		margin: 2px 0 0;
		font-size: 0.8125rem;
		color: var(--danger);
	}
	.date-field :global(.input[aria-invalid='true']) {
		border-color: var(--danger);
	}
</style>
