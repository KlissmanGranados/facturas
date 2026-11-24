<script lang="ts">
	import { LOCALES, type Locale } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';
	import { localeName } from '../labels';
	import TextField from '../components/TextField.svelte';

	const store = app();
	let username = $state('');
	let password = $state('');
	let busy = $state(false);

	const ready = $derived(username.trim() !== '' && password !== '' && !busy);

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (!ready) return;
		busy = true;
		await store.signIn(username, password);
		password = '';
		busy = false;
	}
</script>

<div class="login">
	<form class="card" onsubmit={submit}>
		<div class="row">
			<span class="brand">{icons.brand}</span>
			<h1>{t('app.name')}</h1>
		</div>
		<p class="muted">{t('login.subtitle')}</p>
		<!-- svelte-ignore a11y_autofocus -->
		<TextField label={t('login.username')} bind:value={username} placeholder={t('login.username_hint')} autocomplete="username" required autofocus />
		<TextField label={t('login.password')} bind:value={password} type="password" autocomplete="current-password" required />
		<div class="field">
			<label class="field-label" for="login-locale">{t('login.language')}</label>
			<select
				id="login-locale"
				class="select"
				value={store.loginLocale}
				onchange={(event) => store.applyLocale(event.currentTarget.value as Locale)}
			>
				{#each LOCALES as option (option)}
					<option value={option}>{localeName(option)}</option>
				{/each}
			</select>
		</div>
		{#if store.loginError}
			<div class="alert" role="alert">{store.loginError}</div>
		{/if}
		<button type="submit" class="btn btn-primary" disabled={!ready}>{t('login.submit')}</button>
	</form>
</div>

<style>
	.login {
		display: flex;
		justify-content: center;
		padding: 60px 16px;
	}

	form {
		width: 100%;
		max-width: 420px;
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
