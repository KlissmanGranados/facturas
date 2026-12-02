<script lang="ts">
	import { LOCALES, setupProblem, emptySetup, type Locale } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';
	import { localeName } from '../labels';
	import TextField from '../components/TextField.svelte';
	import { focusFirstInvalid, type FieldErrors } from './parts/forms';

	const store = app();
	const FORM_ID = 'setup-form';
	let draft = $state(emptySetup());
	let errors = $state<FieldErrors>({});
	let error = $state<string | null>(null);
	let busy = $state(false);

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (busy) return;
		const problem = setupProblem(draft);
		errors = Object.fromEntries(problem.blank.map((field) => [field, t('form.field_required')]));
		if (problem.password) errors[problem.password === 'mismatch' ? 'confirm' : 'password'] = t(problem.password === 'mismatch' ? 'password.err_mismatch' : 'password.err_too_short');
		if (Object.keys(errors).length > 0) {
			error = null;
			await focusFirstInvalid(document.getElementById(FORM_ID));
			return;
		}
		busy = true;
		error = await store.completeSetup(draft);
		busy = false;
	}
</script>

<div class="setup">
	<form id={FORM_ID} class="card" novalidate onsubmit={submit} data-testid="setup-form">
		<div class="row">
			<span class="brand">{icons.brand}</span>
			<h1>{t('setup.title')}</h1>
		</div>
		<p class="muted">{t('setup.intro')}</p>
		<TextField label={t('setup.token')} bind:value={draft.token} bind:error={errors.token} autocomplete="off" autocapitalize="off" spellcheck={false} required />
		<p class="muted note">{t('setup.token_hint')}</p>
		<TextField label={t('login.username')} bind:value={draft.username} bind:error={errors.username} placeholder={t('users.username_hint')} autocomplete="username" required />
		<TextField label={t('users.col_name')} bind:value={draft.displayName} bind:error={errors.displayName} placeholder={t('users.display_name_hint')} autocomplete="name" required />
		<TextField label={t('login.password')} type="password" bind:value={draft.password} bind:error={errors.password} autocomplete="new-password" required />
		<TextField label={t('password.confirm')} type="password" bind:value={draft.confirm} bind:error={errors.confirm} autocomplete="new-password" required />
		<p class="muted note">{t('password.hint')}</p>
		<div class="field">
			<label class="field-label" for="setup-locale">{t('login.language')}</label>
			<select id="setup-locale" class="select" value={store.loginLocale} onchange={(event) => store.applyLocale(event.currentTarget.value as Locale)}>
				{#each LOCALES as option (option)}
					<option value={option}>{localeName(option)}</option>
				{/each}
			</select>
		</div>
		{#if error}
			<div class="alert" role="alert">{error}</div>
		{/if}
		<button type="submit" class="btn btn-primary" disabled={busy}>{t('setup.submit')}</button>
	</form>
</div>

<style>
	.setup {
		display: flex;
		justify-content: center;
		padding: 40px 16px;
	}

	form {
		width: 100%;
		max-width: 460px;
		display: flex;
		flex-direction: column;
		gap: var(--space-md);
	}

	h1 {
		font-size: 22px;
	}

	p {
		margin: 0;
	}

	.note {
		font-size: 12.5px;
	}

	.brand {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 34px;
		height: 34px;
		border-radius: var(--radius-md);
		background: var(--accent);
		color: var(--on-accent);
		font-weight: 800;
	}
</style>
