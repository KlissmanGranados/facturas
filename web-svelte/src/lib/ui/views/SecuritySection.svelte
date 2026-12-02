<script lang="ts">
	import type { MfaSetup } from '#lib/application/ports';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import TextField from '../components/TextField.svelte';
	import PasskeysBlock from './PasskeysBlock.svelte';
	import PasswordChangeForm from './PasswordChangeForm.svelte';
	import { canDisableMfa, canEnableMfa, copyToClipboard, isCode, mfaPanel, normalizeCode } from './parts/security';

	const store = app();
	const user = $derived(store.user);
	const panel = $derived(user ? mfaPanel(user) : 'needs_email');
	const pendingVerify = $derived(user !== null && user.email !== null && !user.emailVerified);

	let busy = $state(false);
	let changingPassword = $state(false);

	/* Email */
	let emailInput = $state('');
	let emailCode = $state('');
	let emailError = $state<string | null>(null);

	async function saveEmail(event: SubmitEvent) {
		event.preventDefault();
		if (busy || emailInput.trim() === '') return;
		busy = true;
		const result = await store.attempt(store.api.setEmail(emailInput.trim()));
		busy = false;
		if ('error' in result) {
			emailError = result.error;
			return;
		}
		emailError = null;
		emailCode = '';
		store.applyUser(result.value);
		store.toastOk(t('security.code_sent', { email: result.value.email ?? '' }));
	}

	async function verifyEmail(event: SubmitEvent) {
		event.preventDefault();
		if (busy || !isCode(emailCode)) return;
		busy = true;
		const result = await store.attempt(store.api.verifyEmail(emailCode));
		busy = false;
		if ('error' in result) {
			emailError = result.error;
			return;
		}
		emailError = null;
		emailCode = '';
		emailInput = '';
		store.applyUser(result.value);
		store.toastOk(t('security.email_verified_ok'));
	}

	async function resend() {
		if (busy || !user?.email) return;
		busy = true;
		const result = await store.attempt(store.api.setEmail(user.email));
		busy = false;
		if ('error' in result) {
			emailError = result.error;
			return;
		}
		emailError = null;
		store.toastOk(t('security.code_sent', { email: user.email }));
	}

	/* 2FA */
	let setup = $state<MfaSetup | null>(null);
	let enableCode = $state('');
	let mfaError = $state<string | null>(null);
	let copied = $state(false);
	let enablePassword = $state('');
	let disablePassword = $state('');
	let disableCode = $state('');
	let disableHint = $state<string | null>(null);

	async function startSetup() {
		if (busy) return;
		busy = true;
		const result = await store.attempt(store.api.mfaSetup());
		busy = false;
		if ('error' in result) {
			mfaError = result.error;
			return;
		}
		mfaError = null;
		enableCode = '';
		enablePassword = '';
		copied = false;
		setup = result.value;
	}

	async function copySecret() {
		if (!setup) return;
		copied = await copyToClipboard(navigator.clipboard, setup.secret);
		if (copied) setTimeout(() => (copied = false), 2000);
	}

	async function enable(event: SubmitEvent) {
		event.preventDefault();
		if (busy || !canEnableMfa(enablePassword, enableCode)) return;
		busy = true;
		const result = await store.attempt(store.api.mfaEnable(enablePassword, enableCode));
		busy = false;
		enablePassword = '';
		if ('error' in result) {
			mfaError = result.error;
			return;
		}
		mfaError = null;
		setup = null;
		enableCode = '';
		store.mfaResetNotice = false;
		store.applyUser(result.value);
		store.toastOk(t('security.mfa_enabled_ok'));
	}

	async function sendDisableCode() {
		if (busy) return;
		busy = true;
		const result = await store.attempt(store.api.mfaDisableEmail());
		busy = false;
		if ('error' in result) {
			mfaError = result.error;
			return;
		}
		mfaError = null;
		disableCode = '';
		disableHint = result.value.emailHint;
		store.toastOk(t('security.code_sent', { email: result.value.emailHint }));
	}

	async function disable(event: SubmitEvent) {
		event.preventDefault();
		if (busy || !canDisableMfa(disablePassword, disableCode)) return;
		busy = true;
		const result = await store.attempt(store.api.mfaDisable(disablePassword, disableCode));
		busy = false;
		disablePassword = '';
		if ('error' in result) {
			mfaError = result.error;
			return;
		}
		mfaError = null;
		disableCode = '';
		disableHint = null;
		store.applyUser(result.value);
		store.toastOk(t('security.mfa_disabled_ok'));
	}
</script>

<section class="card stack" id="security">
	<h2 class="section-title">{t('security.title')}</h2>
	<p class="muted">{t('security.hint')}</p>
	{#if store.mfaResetNotice}
		<div class="alert warning" role="status">{t('security.reset_notice')}</div>
	{/if}

	<h3 class="sub">{t('password.title')}</h3>
	{#if changingPassword}
		<PasswordChangeForm ondone={() => (changingPassword = false)} cancel={() => (changingPassword = false)} />
	{:else}
		<div>
			<button type="button" class="btn" data-testid="password-change-open" onclick={() => (changingPassword = true)}>{t('password.change')}</button>
		</div>
	{/if}

	<h3 class="sub">{t('security.email')}</h3>
	<p class="row">
		<span>{user?.email ?? t('security.no_email')}</span>
		{#if user?.email}
			<span class="badge" class:success={user.emailVerified} class:warning={!user.emailVerified}>
				{user.emailVerified ? t('security.verified') : t('security.unverified')}
			</span>
		{/if}
	</p>
	{#if pendingVerify}
		<form class="stack narrow" onsubmit={verifyEmail}>
			<p class="muted">{t('security.verify_hint', { email: user?.email ?? '' })}</p>
			<TextField label={t('security.code')} bind:value={emailCode} inputmode="numeric" autocomplete="one-time-code" maxlength={6} oninput={() => (emailCode = normalizeCode(emailCode))} required />
			<div class="row">
				<button type="submit" class="btn btn-primary" disabled={busy || !isCode(emailCode)}>{t('security.verify')}</button>
				<button type="button" class="btn" disabled={busy} onclick={resend}>{t('security.resend')}</button>
			</div>
		</form>
	{/if}
	<form class="stack narrow" onsubmit={saveEmail}>
		<TextField label={user?.email ? t('security.change_email') : t('security.set_email')} bind:value={emailInput} type="email" autocomplete="email" placeholder={t('settings.issuer_email_hint')} />
		<div>
			<button type="submit" class="btn" disabled={busy || emailInput.trim() === ''}>{t('security.send_code')}</button>
		</div>
	</form>
	{#if emailError}
		<div class="alert" role="alert">{emailError}</div>
	{/if}

	<h3 class="sub">{t('security.mfa')}</h3>
	{#if panel === 'needs_email'}
		<p class="muted">{t('security.mfa_needs_email')}</p>
	{:else if panel === 'can_enable'}
		{#if setup === null}
			<p class="muted">{t('security.mfa_intro')}</p>
			<div>
				<button type="button" class="btn btn-primary" disabled={busy} onclick={startSetup}>{t('security.mfa_enable')}</button>
			</div>
		{:else}
			<form class="stack narrow" onsubmit={enable}>
				<p class="muted">{t('security.mfa_scan')}</p>
				<img class="qr" alt={t('security.qr_alt')} src={`data:image/png;base64,${setup.qrPngBase64}`} />
				<div class="field">
					<label class="field-label" for="mfa-secret">{t('security.secret')}</label>
					<div class="row">
						<input id="mfa-secret" class="input" readonly value={setup.secret} />
						<button type="button" class="btn" onclick={copySecret}>{copied ? t('security.copied') : t('security.copy')}</button>
					</div>
				</div>
				<a href={setup.otpauthUrl}>{t('security.open_app')}</a>
				<TextField label={t('login.password')} bind:value={enablePassword} type="password" autocomplete="current-password" required />
				<TextField label={t('security.code')} bind:value={enableCode} inputmode="numeric" autocomplete="one-time-code" maxlength={6} oninput={() => (enableCode = normalizeCode(enableCode))} required />
				<div class="row">
					<button type="submit" class="btn btn-primary" disabled={busy || !canEnableMfa(enablePassword, enableCode)}>{t('security.mfa_confirm')}</button>
					<button type="button" class="btn" onclick={() => (setup = null)}>{t('action.cancel')}</button>
				</div>
			</form>
		{/if}
	{:else}
		<p class="row"><span class="badge success">{t('security.mfa_on')}</span></p>
		<form class="stack narrow" onsubmit={disable}>
			<p class="muted">{t('security.mfa_disable_hint')}</p>
			<TextField label={t('login.password')} bind:value={disablePassword} type="password" autocomplete="current-password" required />
			<div>
				<button type="button" class="btn" disabled={busy} onclick={sendDisableCode}>{disableHint === null ? t('security.send_email_code') : t('security.resend')}</button>
			</div>
			{#if disableHint !== null}
				<p class="muted">{t('security.code_sent', { email: disableHint })}</p>
				<TextField label={t('security.email_code')} bind:value={disableCode} inputmode="numeric" autocomplete="one-time-code" maxlength={6} oninput={() => (disableCode = normalizeCode(disableCode))} required />
			{/if}
			<div>
				<button type="submit" class="btn btn-danger" disabled={busy || disableHint === null || !canDisableMfa(disablePassword, disableCode)}>{t('security.mfa_disable')}</button>
			</div>
		</form>
	{/if}
	{#if mfaError}
		<div class="alert" role="alert">{mfaError}</div>
	{/if}

	<PasskeysBlock />
</section>

<style>
	p {
		margin: 0;
	}

	.sub {
		font-size: 15px;
		margin: var(--space-sm) 0 0;
	}

	.narrow {
		max-width: 420px;
	}

	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-sm);
	}

	.qr {
		width: min(200px, 100%);
		height: auto;
		aspect-ratio: 1;
		image-rendering: pixelated;
		background: #fff;
		padding: 8px;
		border-radius: var(--radius-md);
	}
</style>
