<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { DOCUMENT_TYPES, isBillingEmailValid } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { documentType } from '../labels';
	import Modal from '../components/Modal.svelte';
	import TextField from '../components/TextField.svelte';
	import { focusFirstInvalid, requiredErrors, type FieldErrors } from './parts/forms';

	const DOCUMENT_EXAMPLE = 'J-12345678-9';
	const PHONE_EXAMPLE = '0414-0000000';
	const FORM_ID = 'client-form';

	const store = app();
	// Mounted by the root layout only while `store.clientForm` is set; the
	// form object stays the same while the dialog is open.
	const form = store.clientForm!;
	const editing = form.client.id !== null;
	let busy = $state(false);
	let errors = $state<FieldErrors>({});

	/** Whether anything was typed since the dialog opened. */
	const dirty = () => JSON.stringify($state.snapshot(form.client)) !== form.opened;

	function close() {
		store.clientForm = null;
	}

	/** Escape, the backdrop, the close button and «Cancelar» ask first when something was typed. */
	function requestClose() {
		if (!dirty()) {
			close();
			return;
		}
		store.confirm({
			title: t('confirm.discard_title'),
			message: t('confirm.discard_client'),
			confirmLabel: t('confirm.discard_action'),
			cancelLabel: t('confirm.discard_keep'),
			onConfirm: close
		});
	}

	async function save(event: SubmitEvent) {
		event.preventDefault();
		const account = store.account;
		const current = store.clientForm;
		if (!account || !current || busy) return;
		errors = requiredErrors({ name: current.client.name, documentNumber: current.client.documentNumber }, t('form.field_required'));
		if (Object.keys(errors).length > 0) {
			current.error = null;
			await focusFirstInvalid(document.getElementById(FORM_ID));
			return;
		}
		if (!isBillingEmailValid(current.client.billingEmail)) {
			current.error = t('clients.billing_email_invalid', { email: current.client.billingEmail.trim() });
			return;
		}
		const wasEditing = current.client.id !== null;
		busy = true;
		try {
			const saved = await store.clientService.save(account, $state.snapshot(current.client));
			const fromEditor = current.fromEditor;
			store.clientForm = null;
			await store.reload();
			if (fromEditor && saved.id !== null) store.assignClientFromForm(current, saved.id);
			store.toastOk(t(wasEditing ? 'toast.client_updated' : 'toast.client_created', { name: saved.name }));
		} catch (error) {
			const text = store.fail(error);
			if (text && store.clientForm) store.clientForm.error = text;
		} finally {
			busy = false;
		}
	}
</script>

<Modal title={t(editing ? 'clients.edit' : 'clients.new')} width={620} onclose={requestClose}>
	<form id={FORM_ID} class="stack" novalidate onsubmit={save}>
		<p class="muted hint">{t('form.required_hint')}</p>
		<!-- svelte-ignore a11y_autofocus -->
		<TextField label={t('field.name')} bind:value={form.client.name} bind:error={errors.name} placeholder={t('clients.name_hint')} autocomplete="off" required autofocus={!editing} />
		<div class="grid-2">
			<div class="field">
				<label class="field-label" for="client-form-doc-type">{t('field.document_type')}<span class="required" aria-hidden="true">*</span></label>
				<select id="client-form-doc-type" class="select" bind:value={form.client.documentType}>
					{#each DOCUMENT_TYPES as type (type)}
						<option value={type}>{documentType(type)}</option>
					{/each}
				</select>
			</div>
			<TextField
				label={t('field.document_number')}
				bind:value={form.client.documentNumber}
				bind:error={errors.documentNumber}
				placeholder={t('hint.example', { value: DOCUMENT_EXAMPLE })}
				autocomplete="off"
				required
			/>
		</div>
		<div class="grid-2">
			<TextField label={t('field.email')} type="email" inputmode="email" autocomplete="off" bind:value={form.client.email} placeholder={t('clients.email_hint')} />
			<TextField label={t('field.phone')} type="tel" inputmode="tel" autocomplete="off" bind:value={form.client.phone} placeholder={PHONE_EXAMPLE} />
		</div>
		<TextField
			label={t('field.billing_email')}
			type="email"
			inputmode="email"
			autocomplete="off"
			bind:value={form.client.billingEmail}
			placeholder={t('clients.billing_email_hint')}
			aria-describedby="client-form-billing-help"
		/>
		<p id="client-form-billing-help" class="muted hint">{t('clients.billing_email_help')}</p>
		<TextField label={t('field.address')} autocomplete="off" bind:value={form.client.address} placeholder={t('clients.address_hint')} />
		<div class="grid-2">
			<TextField label={t('field.city')} autocomplete="off" bind:value={form.client.city} placeholder={t('clients.city_hint')} />
		</div>
		{#if form.error}
			<div class="alert" role="alert">{form.error}</div>
		{/if}
	</form>

	{#snippet footer()}
		<button type="submit" form={FORM_ID} class="btn btn-primary" disabled={busy}><Icon name="save" /> {t('clients.save')}</button>
		<button type="button" class="btn" onclick={requestClose}>{t('action.cancel')}</button>
	{/snippet}
</Modal>

<style>
	.hint {
		margin: 0;
		font-size: 12.5px;
	}
</style>
