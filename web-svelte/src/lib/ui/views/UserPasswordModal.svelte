<script lang="ts">
	import { passwordProblem, type User } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import Modal from '../components/Modal.svelte';
	import TextField from '../components/TextField.svelte';
	import { focusFirstInvalid, type FieldErrors } from './parts/forms';

	interface Props {
		user: User;
		onclose: () => void;
	}

	let { user, onclose }: Props = $props();

	const store = app();
	const FORM_ID = 'user-password-form';
	let password = $state('');
	let confirm = $state('');
	let errors = $state<FieldErrors>({});
	let error = $state<string | null>(null);
	let busy = $state(false);

	/** Escape, the backdrop, the close button, Cancel and Back ask first when something was typed. */
	const requestClose = () => store.dismissForm(password !== '' || confirm !== '', onclose);

	async function save(event?: SubmitEvent) {
		event?.preventDefault();
		if (busy) return;
		errors = {};
		const problem = passwordProblem(password, confirm);
		if (problem) {
			errors[problem === 'mismatch' ? 'confirm' : 'password'] = t(problem === 'mismatch' ? 'password.err_mismatch' : 'password.err_too_short');
			error = null;
			await focusFirstInvalid(document.getElementById(FORM_ID));
			return;
		}
		busy = true;
		const result = await store.attempt(store.userService.setPassword(user.id, password));
		busy = false;
		if ('error' in result) {
			error = result.error;
			return;
		}
		store.applyListedUser(result.value);
		store.toastOk(t('toast.user_password_set', { name: user.username }));
		onclose();
	}
</script>

<Modal title={t('users.password_title', { name: user.username })} width={460} onclose={requestClose}>
	<form id={FORM_ID} class="stack" novalidate onsubmit={save} data-testid="user-password-form">
		<p class="muted">{t('users.password_message')}</p>
		<TextField label={t('password.new')} type="password" bind:value={password} bind:error={errors.password} autocomplete="new-password" required />
		<TextField label={t('password.confirm')} type="password" bind:value={confirm} bind:error={errors.confirm} autocomplete="new-password" required />
		<p class="muted note">{t('password.hint')}</p>
		{#if error}
			<div class="alert" role="alert">{error}</div>
		{/if}
	</form>
	{#snippet footer()}
		<button type="submit" form={FORM_ID} class="btn btn-primary" disabled={busy}>{t('users.password_save')}</button>
		<button type="button" class="btn" onclick={requestClose}>{t('action.cancel')}</button>
	{/snippet}
</Modal>

<style>
	p {
		margin: 0;
	}

	.note {
		font-size: 12.5px;
	}
</style>
