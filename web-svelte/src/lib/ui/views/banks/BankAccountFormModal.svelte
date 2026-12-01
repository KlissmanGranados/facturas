<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { CURRENCY_CODE_MAX_LENGTH, currencyForBank, KNOWN_BANKS, type BankAccount } from '#lib/domain';
	import { bankErrorMessage } from '#lib/application/banks';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../../app.svelte';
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
	let busy = $state(false);
	let error = $state<string | null>(null);
	let errors = $state<FieldErrors>({});

	function pickBank() {
		if (choice === OTHER) return;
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

<Modal title={t(editing ? 'banks.account_edit' : 'banks.account_new')} width={560} {onclose}>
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
			<TextField label={t('banks.field_bank_code')} bind:value={form.bankCode} bind:error={errors.bankCode} maxlength={4} inputmode="numeric" required />
		</div>
		<TextField label={t('banks.field_alias')} bind:value={form.alias} bind:error={errors.alias} required />
		<div class="grid-2">
			<TextField label={t('banks.field_mask')} bind:value={form.accountMask} maxlength={40} />
			<TextField label={t('banks.field_currency')} bind:value={form.currencyCode} maxlength={CURRENCY_CODE_MAX_LENGTH} />
		</div>
		<p class="muted hint">{t('banks.mask_hint')}</p>
		{#if error}
			<div class="alert" role="alert">{error}</div>
		{/if}
	</form>

	{#snippet footer()}
		<button type="submit" form={FORM_ID} class="btn btn-primary" disabled={busy}><Icon name="save" /> {t('banks.account_save')}</button>
		<button type="button" class="btn" onclick={onclose}>{t('action.cancel')}</button>
	{/snippet}
</Modal>

<style>
	.hint {
		margin: 0;
		font-size: 12.5px;
	}
</style>
