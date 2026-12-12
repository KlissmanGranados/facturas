<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { currencyForBank, currencyOptionLabel, KNOWN_BANKS, PRESET_CURRENCIES, type BankAccount } from '#lib/domain';
	import { bankErrorMessage } from '#lib/application/banks';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../../app.svelte';
	import { currencyName } from '../../labels';
	import Modal from '../../components/Modal.svelte';
	import TextField from '../../components/TextField.svelte';
	import { focusFirstInvalid, requiredErrors, type FieldErrors } from '../parts/forms';

	interface Props {
		/** The account being edited, or a blank one for a new account. */
		initial: BankAccount;
		onsaved: (saved: BankAccount) => void;
		onclose: () => void;
	}

	let { initial, onsaved, onclose }: Props = $props();

	const FORM_ID = 'bank-account-form';
	const OTHER = 'other';

	const store = app();
	// The modal edits a copy taken once when it opens.
	/* svelte-ignore state_referenced_locally */
	const editing = initial.id !== null;
	/* svelte-ignore state_referenced_locally */
	let form = $state<BankAccount>({ ...initial });
	/* svelte-ignore state_referenced_locally */
	let choice = $state(KNOWN_BANKS.some((bank) => bank.code === initial.bankCode) ? initial.bankCode : OTHER);
	/* svelte-ignore state_referenced_locally */
	const pristine = JSON.stringify([$state.snapshot(form), choice]);
	/** Escape, the backdrop, the close button, Cancel and Back ask first when something was typed. */
	const requestClose = () => store.dismissForm(JSON.stringify([$state.snapshot(form), choice]) !== pristine, onclose);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let errors = $state<FieldErrors>({});

	/** The currencies to pick from; one already stored on the account stays selectable. */
	const currencies = $derived([...PRESET_CURRENCIES.map(([code, symbol]) => ({ code, label: currencyOptionLabel(symbol, code, currencyName(code)) })), ...(form.currencyCode && !PRESET_CURRENCIES.some(([code]) => code === form.currencyCode) ? [{ code: form.currencyCode, label: form.currencyCode }] : [])]);

	function pickBank() {
		if (choice === OTHER) {
			// A known bank's code is not carried over: «Otro código» starts a code of its own.
			if (KNOWN_BANKS.some((bank) => bank.code === form.bankCode)) form.bankCode = '';
			return;
		}
		form.bankCode = choice;
		form.currencyCode = currencyForBank(choice, form.currencyCode);
	}

	async function save(event: SubmitEvent) {
		event.preventDefault();
		const account = store.account;
		if (!account || busy) return;
		errors = requiredErrors({ bankCode: form.bankCode, alias: form.alias }, t('form.field_required'));
		if (Object.keys(errors).length > 0) {
			error = null;
			await focusFirstInvalid(document.getElementById(FORM_ID));
			return;
		}
		busy = true;
		try {
			onsaved(await store.bankService.saveAccount(account, $state.snapshot(form)));
		} catch (failure) {
			if (store.fail(failure) !== null) error = bankErrorMessage(failure, t);
		} finally {
			busy = false;
		}
	}
</script>

<Modal title={t(editing ? 'banks.account_edit' : 'banks.account_new')} width={560} onclose={requestClose}>
	<form id={FORM_ID} class="stack" novalidate onsubmit={save}>
		<div class="grid-2">
			<div class="field">
				<label class="field-label" for="bank-choice">{t('banks.field_bank')}</label>
				<select id="bank-choice" class="select" bind:value={choice} onchange={pickBank}>
					{#each KNOWN_BANKS as bank (bank.code)}
						<option value={bank.code}>{bank.name} ({bank.code})</option>
					{/each}
					<option value={OTHER}>{t('banks.bank_other')}</option>
				</select>
			</div>
			{#if choice === OTHER}
				<TextField label={t('banks.field_bank_code')} bind:value={form.bankCode} bind:error={errors.bankCode} maxlength={4} inputmode="numeric" required />
			{/if}
		</div>
		<TextField label={t('banks.field_alias')} bind:value={form.alias} bind:error={errors.alias} required />
		<div class="grid-2">
			<TextField label={t('banks.field_mask')} bind:value={form.accountMask} maxlength={40} />
			<div class="field">
				<label class="field-label" for="bank-currency">{t('banks.field_currency')}</label>
				<select id="bank-currency" class="select" bind:value={form.currencyCode}>
					{#each currencies as option (option.code)}
						<option value={option.code}>{option.label}</option>
					{/each}
				</select>
			</div>
		</div>
		<p class="muted hint">{t('banks.mask_hint')}</p>
		{#if error}
			<div class="alert" role="alert">{error}</div>
		{/if}
	</form>

	{#snippet footer()}
		<button type="submit" form={FORM_ID} class="btn btn-primary" disabled={busy}><Icon name="save" /> {t('banks.account_save')}</button>
		<button type="button" class="btn" onclick={requestClose}>{t('action.cancel')}</button>
	{/snippet}
</Modal>

<style>
	.hint {
		margin: 0;
		font-size: 12.5px;
	}
</style>
