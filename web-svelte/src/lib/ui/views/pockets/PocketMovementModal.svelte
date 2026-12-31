<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import {
		availableCents,
		displayDate,
		feeForReceived,
		feeTooLarge,
		MAX_POCKET_AMOUNT,
		overdraws,
		POCKET_TEXT_MAX_LENGTH,
		receivedCents,
		type Pocket,
		type PocketAttachment,
		type PocketBankMovement,
		type PocketMovement,
		type PocketMovementDraft
	} from '#lib/domain';
	import { isConfirmablePocketError } from '#lib/application/pockets';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../../app.svelte';
	import DateField from '../../components/DateField.svelte';
	import Icon from '../../components/Icon.svelte';
	import Modal from '../../components/Modal.svelte';
	import TextField from '../../components/TextField.svelte';
	import AmountInput from '../invoice/AmountInput.svelte';
	import { addPendingFiles } from '../invoice/rules';
	import { focusFirstInvalid } from '../parts/forms';
	import { pocketMoney } from './money';
	import PocketBankPicker from './PocketBankPicker.svelte';

	interface Props {
		pocket: Pocket;
		initial: PocketMovementDraft;
		/** The stored movement being edited; null when it is new. */
		edited: PocketMovement | null;
		onsaved: () => void;
		onclose: () => void;
	}

	let { pocket, initial, edited, onsaved, onclose }: Props = $props();

	const FORM_ID = 'pocket-movement-form';
	const store = app();
	// The modal edits a copy taken once when it opens.
	/* svelte-ignore state_referenced_locally */
	let form = $state<PocketMovementDraft>({ ...initial });
	/* svelte-ignore state_referenced_locally */
	let bank = $state<PocketBankMovement | null>(edited?.bankMovement ?? null);
	let stored = $state<PocketAttachment[]>([]);
	let removed = $state<PocketAttachment[]>([]);
	let added = $state<File[]>([]);
	let picking = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);
	/** The bank movement does not match and the server asks for a confirmation. */
	let mismatch = $state<string | null>(null);
	let amountError = $state<string | undefined>();
	let feeError = $state<string | undefined>();
	let receivedError = $state<string | undefined>();
	let dateError = $state('');
	let fileInput: HTMLInputElement | undefined = $state();

	const withdrawal = $derived(form.kind === 'withdrawal');
	const feeInvalid = $derived(form.amount > 0 && feeTooLarge(form));
	const tooMuch = $derived(!feeInvalid && overdraws(pocket, edited, form));
	const feeMessage = $derived(feeError || (feeInvalid ? t('pockets.err_fee') : ''));
	const pristine = JSON.stringify($state.snapshot(form));
	const isDirty = () => JSON.stringify($state.snapshot(form)) !== pristine || added.length > 0 || removed.length > 0;
	const requestClose = () => store.dismissForm(isDirty(), onclose);
	const title = $derived(
		edited ? t(withdrawal ? 'pockets.edit_withdrawal' : 'pockets.edit_deposit') : t(withdrawal ? 'pockets.withdraw' : 'pockets.deposit')
	);

	// A confirmation answers for the values it was asked about: any change withdraws it.
	$effect(() => {
		void $state.snapshot(form);
		untrack(() => (mismatch = null));
	});

	onMount(async () => {
		const account = store.account;
		if (!account || !edited || edited.attachmentCount === 0) return;
		stored = (await store.take(store.pocketService.attachments(account, pocket.id, edited.id))) ?? [];
	});

	function choose(movement: PocketBankMovement) {
		picking = false;
		bank = movement;
		form.bankMovementId = movement.id;
		if (form.amount === 0 && movement.currencyCode === pocket.currencyCode) form.amount = Math.abs(movement.amountCents) / 100;
	}

	function unlink() {
		bank = null;
		form.bankMovementId = null;
	}

	function attach(event: Event & { currentTarget: HTMLInputElement }) {
		const input = event.currentTarget;
		added = addPendingFiles(added, [...(input.files ?? [])]);
		input.value = '';
	}

	function removeStored(attachment: PocketAttachment) {
		stored = stored.filter((item) => item.id !== attachment.id);
		removed.push(attachment);
	}

	async function open(attachment: PocketAttachment) {
		if (store.account) await store.take(store.pocketService.openAttachment(store.account, pocket.id, attachment));
	}

	function validate(): boolean {
		dateError = form.bookedOn === '' ? t('date.required') : '';
		if (!amountError && form.amount <= 0) amountError = t('pockets.err_amount');
		return dateError === '' && !amountError && !receivedError && feeMessage === '';
	}

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		await save(false);
	}

	async function save(confirmed: boolean) {
		const account = store.account;
		if (!account || busy) return;
		error = null;
		if (!validate()) {
			await focusFirstInvalid(document.getElementById(FORM_ID));
			return;
		}
		if (tooMuch) return;
		busy = true;
		try {
			const files = { added: [...added], removed: $state.snapshot(removed) };
			const saved = await store.pocketService.saveMovement(account, pocket.id, $state.snapshot(form), files, confirmed);
			if (saved.filesError) {
				const reason = store.fail(saved.filesError);
				if (reason === null) return;
				store.toastError(t('pockets.files_failed', { error: reason }));
			} else store.toastOk(t('pockets.movement_saved'));
			onsaved();
		} catch (failure) {
			const message = store.fail(failure);
			if (message !== null && !confirmed && isConfirmablePocketError(failure)) mismatch = message;
			else {
				mismatch = null;
				error = message;
			}
		} finally {
			busy = false;
		}
	}
</script>

<Modal {title} width={560} onclose={requestClose}>
	<form id={FORM_ID} class="stack" novalidate onsubmit={submit}>
		<p class="muted hint" data-testid="pocket-available">
			{t(withdrawal ? 'pockets.available' : 'pockets.current_balance', {
				amount: pocketMoney(withdrawal ? availableCents(pocket, edited) : pocket.balanceCents, pocket.currencyCode)
			})}
		</p>
		<div class="grid-2">
			<div class="field">
				<label class="field-label" for="pocket-amount">{t('col.amount')} ({pocket.currencyCode})<span class="required" aria-hidden="true">*</span></label>
				<AmountInput id="pocket-amount" class="input" max={MAX_POCKET_AMOUNT} bind:value={form.amount} bind:error={amountError} errorId="pocket-amount-error" data-autofocus />
				{#if amountError}<p id="pocket-amount-error" class="field-error">{amountError}</p>{/if}
			</div>
			<div class="field">
				<label class="field-label" for="pocket-date">{t('col.date')}<span class="required" aria-hidden="true">*</span></label>
				<DateField id="pocket-date" bind:value={form.bookedOn} required onchange={() => (dateError = '')} />
				{#if dateError && form.bookedOn === ''}<p class="field-error" role="alert">{dateError}</p>{/if}
			</div>
		</div>
		<div>
			<div class="grid-2">
				<div class="field">
					<label class="field-label" for="pocket-fee">{t('pockets.fee')} ({pocket.currencyCode})</label>
					<AmountInput id="pocket-fee" class="input" max={MAX_POCKET_AMOUNT} bind:value={form.fee} bind:error={feeError} errorId="pocket-fee-error" />
					{#if feeMessage}<p id="pocket-fee-error" class="field-error" role="alert">{feeMessage}</p>{/if}
				</div>
				<div class="field">
					<label class="field-label" for="pocket-received">{t(withdrawal ? 'pockets.received_withdrawal' : 'pockets.received_deposit')} ({pocket.currencyCode})</label>
					<AmountInput
						id="pocket-received"
						class="input"
						max={form.amount}
						disabled={form.amount <= 0}
						bind:value={() => receivedCents(form) / 100, (received) => (form.fee = feeForReceived(form.amount, received ?? 0))}
						bind:error={receivedError}
						errorId="pocket-received-error"
					/>
					{#if receivedError}<p id="pocket-received-error" class="field-error">{receivedError}</p>{/if}
				</div>
			</div>
			<p class="muted fee-hint">{t(withdrawal ? 'pockets.fee_hint_withdrawal' : 'pockets.fee_hint_deposit')}</p>
		</div>
		{#if tooMuch}
			<div class="alert" role="alert">{t(withdrawal ? 'pockets.overdraw' : 'pockets.overdraw_edit')}</div>
		{/if}
		<TextField label={t('pockets.field_description')} bind:value={form.description} maxlength={POCKET_TEXT_MAX_LENGTH} />

		<section aria-labelledby="pocket-bank-title">
			<h3 id="pocket-bank-title" class="field-label">{t('pockets.bank_title')}</h3>
			{#if bank}
				<div class="linked">
					<div class="linked-text">
						<strong>{pocketMoney(bank.amountCents, bank.currencyCode)}</strong>
						<span class="muted">{displayDate(bank.bookedOn)} · {bank.accountAlias}{bank.reference ? ` · ${bank.reference}` : ''}</span>
						{#if bank.description}<span class="muted">{bank.description}</span>{/if}
					</div>
					<button type="button" class="btn" onclick={unlink}>{t('pockets.bank_unlink')}</button>
				</div>
			{:else}
				<button type="button" class="btn" onclick={() => (picking = true)}><Icon name="bank" /> {t('pockets.bank_choose')}</button>
			{/if}
		</section>

		<section aria-labelledby="pocket-files-title">
			<h3 id="pocket-files-title" class="field-label">{t('pockets.files_title')}</h3>
			<input bind:this={fileInput} type="file" multiple hidden onchange={attach} data-testid="pocket-files" />
			{#if stored.length + added.length > 0}
				<ul class="files">
					{#each stored as attachment (attachment.id)}
						<li>
							<button type="button" class="btn-link file" title={t('attachments.open')} onclick={() => open(attachment)}><Icon name="document" /> {attachment.fileName}</button>
							<button type="button" class="btn btn-icon danger" title={t('attachments.remove')} aria-label={t('attachments.remove')} onclick={() => removeStored(attachment)}><Icon name="delete" /></button>
						</li>
					{/each}
					{#each added as file, i (i)}
						<li>
							<span class="file"><Icon name="document" /> {file.name} <span class="badge success">{t('attachments.new')}</span></span>
							<button type="button" class="btn btn-icon danger" title={t('attachments.remove')} aria-label={t('attachments.remove')} onclick={() => added.splice(i, 1)}><Icon name="delete" /></button>
						</li>
					{/each}
				</ul>
			{/if}
			<button type="button" class="btn" onclick={() => fileInput?.click()}><Icon name="attach" /> {t('attachments.add')}</button>
		</section>

		{#if error}<div class="alert" role="alert">{error}</div>{/if}
		{#if mismatch}
			<div class="alert warning" role="alertdialog" aria-label={t('pockets.mismatch_title')}>
				<strong>{t('pockets.mismatch_title')}</strong>
				<p>{mismatch}</p>
				<button type="button" class="btn btn-primary" disabled={busy} onclick={() => save(true)}>{t('pockets.mismatch_confirm')}</button>
			</div>
		{/if}
	</form>

	{#snippet footer()}
		<button type="submit" form={FORM_ID} class="btn btn-primary" disabled={busy || tooMuch}><Icon name="save" /> {t('pockets.movement_save')}</button>
		<button type="button" class="btn" onclick={requestClose}>{t('action.cancel')}</button>
	{/snippet}
</Modal>

{#if picking}
	<PocketBankPicker target={{ amount: form.amount, fee: form.fee }} onpick={choose} onclose={() => (picking = false)} />
{/if}

<style>
	.hint {
		margin: 0;
	}

	.fee-hint {
		margin: var(--space-xs) 0 0;
		font-size: var(--font-sm);
	}

	.alert p {
		margin: var(--space-xs) 0 var(--space-sm);
	}

	h3 {
		margin: 0 0 var(--space-xs);
	}

	.linked,
	.files li {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-sm);
	}

	.linked {
		padding: var(--space-sm);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
	}

	.linked-text {
		display: flex;
		flex-direction: column;
		min-width: 0;
		font-size: var(--font-sm);
		overflow-wrap: anywhere;
	}

	.files {
		display: grid;
		gap: var(--space-xs);
		margin: 0 0 var(--space-sm);
		padding: 0;
		list-style: none;
	}

	.file {
		min-width: 0;
		text-align: left;
		overflow-wrap: anywhere;
	}
</style>
