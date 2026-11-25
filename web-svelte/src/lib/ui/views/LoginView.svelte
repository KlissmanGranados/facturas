<script lang="ts">
	import { LOCALES, type Locale } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';
	import { localeName } from '../labels';
	import TextField from '../components/TextField.svelte';
	import { isCode, normalizeCode } from './parts/security';

	const store = app();
	let username = $state('');
	let password = $state('');
	let code = $state('');
	let busy = $state(false);

	const flow = $derived(store.loginState);
	const ready = $derived(username.trim() !== '' && password !== '' && !busy);
	const codeReady = $derived(isCode(code) && !busy);
	const recovering = $derived(flow.step === 'recovery');
	const awaitingEmail = $derived(flow.step === 'recovery' && flow.hint === null);

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (!ready) return;
		busy = true;
		await store.signIn(username, password);
		password = '';
		busy = false;
	}

	async function submitCode(event: SubmitEvent) {
		event.preventDefault();
		if (!codeReady) return;
		busy = true;
		await store.submitCode(code);
		busy = false;
		code = '';
	}

	async function sendEmail() {
		if (busy) return;
		busy = true;
		await store.sendRecoveryEmail();
		busy = false;
	}

	function lost() {
		code = '';
		store.lostSecondFactor();
	}

	function back() {
		code = '';
		store.backToPassword();
	}
</script>

<div class="login">
	{#if flow.step === 'password'}
		<form class="card" onsubmit={submit}>
			<div class="row">
				<span class="brand">{icons.brand}</span>
				<h1>{t('app.name')}</h1>
			</div>
			<p class="muted">{t('login.subtitle')}</p>
			{#if flow.expired}
				<div class="alert warning" role="status">{t('login.mfa_expired')}</div>
			{/if}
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
	{:else}
		<form class="card" onsubmit={submitCode}>
			<div class="row">
				<span class="brand">{icons.brand}</span>
				<h1>{recovering ? t('login.recovery_title') : t('login.mfa_title')}</h1>
			</div>
			{#if flow.step === 'recovery'}
				{#if flow.hint === null}
					<p class="muted">{t('login.recovery_intro')}</p>
					{#if store.loginError}
						<div class="alert" role="alert">{store.loginError}</div>
					{/if}
					<button type="button" class="btn btn-primary" disabled={busy} onclick={sendEmail}>{t('login.recovery_send')}</button>
				{:else}
					<p class="muted">{t('login.recovery_sent', { email: flow.hint })}</p>
				{/if}
			{:else}
				<p class="muted">{t('login.mfa_hint')}</p>
			{/if}
			{#if !awaitingEmail}
				<!-- svelte-ignore a11y_autofocus -->
				<TextField
					label={t('login.mfa_code')}
					bind:value={code}
					inputmode="numeric"
					autocomplete="one-time-code"
					maxlength={6}
					placeholder="000000"
					oninput={() => (code = normalizeCode(code))}
					required
					autofocus
				/>
				{#if store.loginError}
					<div class="alert" role="alert">{store.loginError}</div>
				{/if}
				<button type="submit" class="btn btn-primary" disabled={!codeReady}>{t('login.mfa_verify')}</button>
			{/if}
			<div class="links">
				{#if flow.step === 'code'}
					<button type="button" class="link" onclick={lost}>{t('login.mfa_lost')}</button>
				{:else}
					<button type="button" class="link" onclick={() => store.backToCode()}>{t('login.mfa_use_app')}</button>
					{#if flow.hint !== null}
						<button type="button" class="link" disabled={busy} onclick={sendEmail}>{t('login.recovery_resend')}</button>
					{/if}
				{/if}
				<button type="button" class="link" onclick={back}>{t('login.mfa_cancel')}</button>
			</div>
		</form>
	{/if}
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

	.links {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-md);
	}

	.link {
		background: none;
		border: 0;
		padding: 0;
		font: inherit;
		color: var(--accent-hover);
		text-decoration: underline;
		cursor: pointer;
	}

	.link:disabled {
		opacity: 0.5;
		cursor: default;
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
