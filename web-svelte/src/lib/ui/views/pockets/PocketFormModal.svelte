<script lang="ts">
	import { currencyOptionLabel, POCKET_NAME_MAX_LENGTH, POCKET_TEXT_MAX_LENGTH, PRESET_CURRENCIES, type Pocket, type PocketDraft } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../../app.svelte';
	import Icon from '../../components/Icon.svelte';
	import Modal from '../../components/Modal.svelte';
	import TextField from '../../components/TextField.svelte';
	import { currencyName } from '../../labels';
	import { focusFirstInvalid, requiredErrors, type FieldErrors } from '../parts/forms';

	interface Props {
		initial: PocketDraft;
		/** A pocket with movements keeps its currency. */
		currencyLocked: boolean;
		onsaved: (saved: Pocket) => void;
		onclose: () => void;
	}

	let { initial, currencyLocked, onsaved, onclose }: Props = $props();

	const FORM_ID = 'pocket-form';
	const store = app();
	// The modal edits a copy taken once when it opens.
	/* svelte-ignore state_referenced_locally */
	let form = $state<PocketDraft>({ ...initial });
	const pristine = JSON.stringify($state.snapshot(form));
	const requestClose = () => store.dismissForm(JSON.stringify($state.snapshot(form)) !== pristine, onclose);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let errors = $state<FieldErrors>({});

	/** The currencies to pick from; the one the pocket already has stays selectable. */
	const currencies = $derived([
		...PRESET_CURRENCIES.map(([code, symbol]) => ({ code, label: currencyOptionLabel(symbol, code, currencyName(code)) })),
		...(PRESET_CURRENCIES.some(([code]) => code === form.currencyCode) ? [] : [{ code: form.currencyCode, label: form.currencyCode }])
	]);

	async function save(event: SubmitEvent) {
		event.preventDefault();
		const account = store.account;
		if (!account || busy) return;
		errors = requiredErrors({ name: form.name }, t('form.field_required'));
		if (Object.keys(errors).length > 0) {
			await focusFirstInvalid(document.getElementById(FORM_ID));
			return;
		}
		busy = true;
		error = null;
		try {
			onsaved(await store.pocketService.save(account, $state.snapshot(form)));
		} catch (failure) {
			error = store.fail(failure);
		} finally {
			busy = false;
		}
	}
</script>

<Modal title={t(form.id === null ? 'pockets.new' : 'pockets.edit')} width={520} onclose={requestClose}>
	<form id={FORM_ID} class="stack" novalidate onsubmit={save}>
		<TextField label={t('pockets.field_name')} bind:value={form.name} bind:error={errors.name} maxlength={POCKET_NAME_MAX_LENGTH} required />
		<TextField label={t('pockets.field_description')} bind:value={form.description} maxlength={POCKET_TEXT_MAX_LENGTH} multiline rows={2} />
		<div class="field">
			<label class="field-label" for="pocket-currency">{t('pockets.field_currency')}</label>
			<select id="pocket-currency" class="select" bind:value={form.currencyCode} disabled={currencyLocked} aria-describedby={currencyLocked ? 'pocket-currency-hint' : undefined}>
				{#each currencies as option (option.code)}
					<option value={option.code}>{option.label}</option>
				{/each}
			</select>
			{#if currencyLocked}<p id="pocket-currency-hint" class="muted hint">{t('pockets.currency_locked')}</p>{/if}
		</div>
		{#if error}<div class="alert" role="alert">{error}</div>{/if}
	</form>

	{#snippet footer()}
		<button type="submit" form={FORM_ID} class="btn btn-primary" disabled={busy}><Icon name="save" /> {t('pockets.save')}</button>
		<button type="button" class="btn" onclick={requestClose}>{t('action.cancel')}</button>
	{/snippet}
</Modal>

<style>
	.hint {
		margin: var(--space-xs) 0 0;
		font-size: var(--font-xs);
	}
</style>
