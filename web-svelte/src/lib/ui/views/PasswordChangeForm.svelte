<script lang="ts">
	import { emptyPasswordChange, passwordChangeProblem, type PasswordChange } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import TextField from '../components/TextField.svelte';
	import { focusFirstInvalid, type FieldErrors } from './parts/forms';

	interface Props {
		/** Called after the password was changed. */
		ondone?: () => void;
		/** A second button next to the submit (for example «Cancel»). */
		cancel?: () => void;
		id?: string;
	}

	let { ondone, cancel, id = 'password-form' }: Props = $props();

	const store = app();
	let change = $state<PasswordChange>(emptyPasswordChange());
	let errors = $state<FieldErrors>({});
	let error = $state<string | null>(null);
	let busy = $state(false);

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (busy) return;
		errors = {};
		const problem = passwordChangeProblem(change);
		if (problem === 'current_required') errors.current = t('form.field_required');
		else if (problem === 'same') errors.next = t('password.err_same');
		else if (problem === 'mismatch') errors.confirm = t('password.err_mismatch');
		else if (problem === 'too_short') errors.next = t('password.err_too_short');
		if (problem) {
			error = null;
			await focusFirstInvalid(document.getElementById(id));
			return;
		}
		busy = true;
		const result = await store.changePassword($state.snapshot(change));
		busy = false;
		error = result;
		if (result === null) {
			change = emptyPasswordChange();
			ondone?.();
		}
	}
</script>

<form {id} class="stack narrow" novalidate onsubmit={submit} data-testid="password-form">
	<TextField label={t('password.current')} type="password" bind:value={change.current} bind:error={errors.current} autocomplete="current-password" required />
	<TextField label={t('password.new')} type="password" bind:value={change.next} bind:error={errors.next} autocomplete="new-password" required />
	<TextField label={t('password.confirm')} type="password" bind:value={change.confirm} bind:error={errors.confirm} autocomplete="new-password" required />
	<p class="muted note">{t('password.hint')}</p>
	{#if error}
		<div class="alert" role="alert">{error}</div>
	{/if}
	<div class="actions">
		<button type="submit" class="btn btn-primary" disabled={busy}>{t('password.submit')}</button>
		{#if cancel}<button type="button" class="btn" onclick={cancel}>{t('action.cancel')}</button>{/if}
	</div>
</form>

<style>
	.narrow {
		width: 100%;
		max-width: 420px;
	}

	p {
		margin: 0;
	}

	.note {
		font-size: 12.5px;
	}

	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-sm);
	}
</style>
