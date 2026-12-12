<script lang="ts">
	import { LOCALES, type Locale } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';
	import { localeName } from '../labels';
	import { onDestroy, untrack } from 'svelte';
	import Icon from '../components/Icon.svelte';
	import TextField from '../components/TextField.svelte';
	import { isCode, normalizeCode } from './parts/security';
	import { focusFirstInvalid, type FieldErrors } from './parts/forms';

	const store = app();
	let username = $state('');
	let password = $state('');
	let code = $state('');
	let busy = $state(false);

	const flow = $derived(store.loginState);
	let showPassword = $state(false);
	let errors = $state<FieldErrors>({});
	let form: HTMLFormElement | undefined = $state();
	const codeReady = $derived(isCode(code) && !busy);
	const recovering = $derived(flow.step === 'recovery');
	const awaitingEmail = $derived(flow.step === 'recovery' && flow.hint === null);

	// The passkey policy lives in the store's controller: the view reports the step it shows and forwards taps.
	const passkey = store.passkeyLogin;
	const step = $derived(flow.step);
	const passkeyBusy = $derived(passkey.status !== 'idle');

	// Password step: the prefilled hint.
	$effect(() => {
		if (flow.step === 'password' && flow.username && untrack(() => username) === '') username = flow.username;
	});

	// Only a change of the primitive step matters: a new `loginState` object of the same step does nothing.
	$effect(() => {
		const current = step;
		untrack(() => passkey.enter(current));
	});

	onDestroy(() => passkey.unmount());

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (busy) return;
		passkey.abortConditional();
		errors = {};
		if (username.trim() === '') errors.username = t('form.field_required');
		if (password === '') errors.password = t('form.field_required');
		if (Object.keys(errors).length > 0) {
			await focusFirstInvalid(form);
			return;
		}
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
		<form class="card" novalidate bind:this={form} onsubmit={submit}>
			<div class="row">
				<span class="brand">{icons.brand}</span>
				<h1>{t('app.name')}</h1>
			</div>
			<p class="muted">{t('login.subtitle')}</p>
			{#if flow.expired}
				<div class="alert warning" role="status">{t('login.mfa_expired')}</div>
			{/if}
			<!-- svelte-ignore a11y_autofocus -->
			<TextField label={t('login.username')} bind:value={username} bind:error={errors.username} placeholder={t('login.username_hint')} autocomplete="username webauthn" required autofocus />
			<TextField label={t('login.password')} bind:value={password} bind:error={errors.password} type={showPassword ? 'text' : 'password'} autocomplete="current-password" required>
				{#snippet trailing()}
					<button type="button" class="btn" aria-pressed={showPassword} aria-label={t(showPassword ? 'login.hide_password' : 'login.show_password')} onclick={() => (showPassword = !showPassword)}>{t(showPassword ? 'login.hide' : 'login.show')}</button>
				{/snippet}
			</TextField>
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
			<button type="submit" class="btn btn-primary" disabled={busy}>{t('login.submit')}</button>
			{#if passkey.notice}
				<p class="muted" role="status" data-testid="passkey-notice">{t('login.passkey_dismissed')}</p>
			{/if}
			{#if passkey.offered}
				<button type="button" class="btn" data-testid="passkey-signin-offer" disabled={passkeyBusy} aria-busy={passkeyBusy} onclick={() => passkey.tap()}>
					<Icon name="fingerprint" size="22px" />
					{t(passkeyBusy ? 'login.passkey_pending' : 'login.passkey_button')}
				</button>
			{/if}
		</form>
	{:else if flow.step === 'passkey'}
		<div class="card passkey" data-testid="passkey-step">
			<div class="row">
				<span class="brand">{icons.brand}</span>
				<h1>{t('login.passkey_greeting', { name: flow.username })}</h1>
			</div>
			<p class="muted">{t('login.passkey_hint')}</p>
			{#if store.loginError}
				<div class="alert" role="alert">{store.loginError}</div>
			{/if}
			{#if passkey.notice}
				<p class="muted" role="status" data-testid="passkey-notice">{t('login.passkey_dismissed')}</p>
			{/if}
			<button type="button" class="btn btn-primary passkey-button" data-testid="passkey-signin" disabled={passkeyBusy} aria-busy={passkeyBusy} onclick={() => passkey.tap()}>
				<Icon name="fingerprint" size="22px" />
				{t(passkeyBusy ? 'login.passkey_pending' : 'login.passkey_button')}
			</button>
			<div class="links">
				<button type="button" class="btn-link is-underlined" data-testid="passkey-use-password" onclick={() => store.usePassword()}>{t('login.use_password')}</button>
			</div>
		</div>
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
					<button type="button" class="btn-link is-underlined" onclick={lost}>{t('login.mfa_lost')}</button>
				{:else}
					<button type="button" class="btn-link is-underlined" onclick={() => store.backToCode()}>{t('login.mfa_use_app')}</button>
					{#if flow.hint !== null}
						<button type="button" class="btn-link is-underlined" disabled={busy} onclick={sendEmail}>{t('login.recovery_resend')}</button>
					{/if}
				{/if}
				<button type="button" class="btn-link is-underlined" onclick={back}>{t('login.mfa_cancel')}</button>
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

	/* Desktop: the card sits in the middle of the window instead of hugging the top. */
	@media (min-width: 900px) {
		.login {
			min-height: 100dvh;
			box-sizing: border-box;
			align-items: center;
			padding-block: 24px;
		}
	}

	form,
	.passkey {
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

	.passkey {
		display: flex;
		flex-direction: column;
		gap: var(--space-md);
		max-width: 420px;
	}

	.passkey-button {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: var(--space-sm, 8px);
		min-height: 56px;
		font-size: 17px;
	}

	.links {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-md);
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
