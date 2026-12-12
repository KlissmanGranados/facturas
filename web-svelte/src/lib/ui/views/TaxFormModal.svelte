<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import Modal from '../components/Modal.svelte';
	import TextField from '../components/TextField.svelte';
	import { clampRate, focusFirstInvalid, requiredErrors, type FieldErrors } from './parts/forms';

	const FORM_ID = 'tax-form';

	const store = app();
	// Mounted by the root layout only while `store.taxForm` is set; the form
	// object stays the same while the dialog is open.
	const form = store.taxForm!;
	const editing = form.tax.id !== null;
	/** The rate as typed; it is kept between 0 and 100 % when it is committed. */
	let rate = $state<number | null>(form.tax.rate);
	let busy = $state(false);
	let errors = $state<FieldErrors>({});

	function commitRate() {
		rate = clampRate(rate ?? 0);
		form.tax.rate = rate;
	}

	function close() {
		store.taxForm = null;
	}

	/** What the user can change, serialized: the dialog is dirty when it differs from how it opened. */
	const typed = () => JSON.stringify([$state.snapshot(form.tax), rate]);
	const opened = typed();
	/** Escape, the backdrop, the close button, Cancel and Back ask first when something was typed. */
	const requestClose = () => store.dismissForm(typed() !== opened, close);

	async function save(event: SubmitEvent) {
		event.preventDefault();
		const account = store.account;
		const current = store.taxForm;
		if (!account || !current || busy) return;
		commitRate();
		errors = requiredErrors({ name: current.tax.name }, t('form.field_required'));
		if (Object.keys(errors).length > 0) {
			current.error = null;
			await focusFirstInvalid(document.getElementById(FORM_ID));
			return;
		}
		const wasEditing = current.tax.id !== null;
		busy = true;
		try {
			const saved = await store.saveTax(account, $state.snapshot(current.tax));
			store.taxForm = null;
			store.toastOk(t(wasEditing ? 'toast.tax_updated' : 'toast.tax_created', { name: saved.name }));
		} catch (error) {
			const text = store.fail(error);
			if (text && store.taxForm) store.taxForm.error = text;
		} finally {
			busy = false;
		}
	}
</script>

<Modal title={t(editing ? 'taxes.edit' : 'taxes.new')} width={480} onclose={requestClose}>
	<form id={FORM_ID} class="stack" novalidate onsubmit={save}>
		{#if editing}
			<p class="muted hint">{t('taxes.edit_hint')}</p>
		{/if}
		<!-- svelte-ignore a11y_autofocus -->
		<TextField label={t('taxes.field_name')} bind:value={form.tax.name} bind:error={errors.name} placeholder={t('taxes.name_hint')} required autofocus={!editing} />
		<div class="field rate">
			<label class="field-label" for="tax-form-rate">{t('taxes.col_rate')}<span class="required" aria-hidden="true">*</span></label>
			<div class="row">
				<input id="tax-form-rate" class="input" type="number" inputmode="decimal" autocomplete="off" min="0" max="100" step="0.1" bind:value={rate} onchange={commitRate} />
				<span class="muted">%</span>
			</div>
		</div>
		<label class="checkbox"><input type="checkbox" bind:checked={form.tax.active} /> {t('taxes.active_check')}</label>
		<label class="checkbox" class:disabled={!form.tax.active}>
			<input type="checkbox" bind:checked={form.tax.isDefault} disabled={!form.tax.active} />
			{t('taxes.default_check')}
		</label>
		{#if form.error}
			<div class="alert" role="alert">{form.error}</div>
		{/if}
	</form>

	{#snippet footer()}
		<button type="submit" form={FORM_ID} class="btn btn-primary" disabled={busy}><Icon name="save" /> {t('taxes.save')}</button>
		<button type="button" class="btn" onclick={requestClose}>{t('action.cancel')}</button>
	{/snippet}
</Modal>

<style>
	.hint {
		margin: 0;
		font-size: 12.5px;
	}

	.rate input {
		width: 100%;
		max-width: 140px;
	}

	.checkbox.disabled {
		opacity: 0.55;
		cursor: default;
	}
</style>
