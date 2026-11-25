<script lang="ts">
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';
	import Modal from '../components/Modal.svelte';
	import TextField from '../components/TextField.svelte';
	import { clampRate } from './parts/forms';

	const FORM_ID = 'withholding-form';

	const store = app();
	// Mounted by the root layout only while `store.withholdingForm` is set; the form
	// object stays the same while the dialog is open.
	const form = store.withholdingForm!;
	const editing = form.withholding.id !== null;
	/** The rate as typed; it is kept between 0 and 100 % when it is committed. */
	let rate = $state<number | null>(form.withholding.rate);
	/** The subtrahend as typed (VES); empty or 0 means none. */
	let subtrahend = $state<number | null>(form.withholding.subtrahend ?? null);
	let busy = $state(false);

	function commitRate() {
		rate = clampRate(rate ?? 0);
		form.withholding.rate = rate;
	}

	function close() {
		store.withholdingForm = null;
	}

	async function save(event: SubmitEvent) {
		event.preventDefault();
		const account = store.account;
		const current = store.withholdingForm;
		if (!account || !current || busy) return;
		commitRate();
		form.withholding.subtrahend = subtrahend !== null && Number.isFinite(subtrahend) && subtrahend > 0 ? subtrahend : null;
		const wasEditing = current.withholding.id !== null;
		busy = true;
		try {
			const saved = await store.withholdingService.save(account, $state.snapshot(current.withholding));
			store.withholdingForm = null;
			await store.reload();
			store.toastOk(t(wasEditing ? 'toast.withholding_updated' : 'toast.withholding_created', { name: saved.name }));
		} catch (error) {
			const text = store.fail(error);
			if (text && store.withholdingForm) store.withholdingForm.error = text;
		} finally {
			busy = false;
		}
	}
</script>

<Modal title={t(editing ? 'withholdings.edit' : 'withholdings.new')} width={480} onclose={close}>
	<form id={FORM_ID} class="stack" novalidate onsubmit={save}>
		{#if editing}
			<p class="muted hint">{t('withholdings.edit_hint')}</p>
		{/if}
		<!-- svelte-ignore a11y_autofocus -->
		<TextField label={t('withholdings.field_name')} bind:value={form.withholding.name} placeholder={t('withholdings.name_hint')} required autofocus={!editing} />
		<div class="field rate">
			<label class="field-label" for="withholding-form-rate">{t('withholdings.col_rate')}<span class="required" aria-hidden="true">*</span></label>
			<div class="row">
				<input id="withholding-form-rate" class="input" type="number" min="0" max="100" step="0.1" bind:value={rate} onchange={commitRate} />
				<span class="muted">%</span>
			</div>
		</div>
		<div class="field">
			<label class="field-label" for="withholding-form-base">{t('withholdings.col_base')}</label>
			<select id="withholding-form-base" class="select" bind:value={form.withholding.base}>
				<option value="subtotal">{t('withholdings.base_subtotal')}</option>
				<option value="taxes">{t('withholdings.base_taxes')}</option>
			</select>
		</div>
		<div class="field rate">
			<label class="field-label" for="withholding-form-subtrahend">{t('withholdings.field_subtrahend')}</label>
			<input id="withholding-form-subtrahend" class="input" type="number" min="0" step="0.01" bind:value={subtrahend} />
			<p class="muted hint">{t('withholdings.subtrahend_hint')}</p>
		</div>
		<label class="checkbox"><input type="checkbox" bind:checked={form.withholding.active} /> {t('withholdings.active_check')}</label>
		<label class="checkbox" class:disabled={!form.withholding.active}>
			<input type="checkbox" bind:checked={form.withholding.isDefault} disabled={!form.withholding.active} />
			{t('withholdings.default_check')}
		</label>
		{#if form.error}
			<div class="alert" role="alert">{form.error}</div>
		{/if}
	</form>

	{#snippet footer()}
		<button type="submit" form={FORM_ID} class="btn btn-primary" disabled={busy}>{icons.save} {t('withholdings.save')}</button>
		<button type="button" class="btn" onclick={close}>{t('action.cancel')}</button>
	{/snippet}
</Modal>

<style>
	.hint {
		margin: 0;
		font-size: 12.5px;
	}

	.rate input {
		width: 140px;
	}

	.checkbox.disabled {
		opacity: 0.55;
		cursor: default;
	}
</style>
