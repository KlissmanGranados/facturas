<script lang="ts">
	import { onDestroy } from 'svelte';
	import {
		accountId,
		applySmtpPreset,
		detectSmtpProvider,
		emptySmtp,
		followUsername,
		formatCountdown,
		isPollActive,
		isSmtpValid,
		microsoftPollDelayMs,
		recipientsValid,
		secondsLeft,
		SMTP_PRESETS,
		type MicrosoftConnectSession,
		parseSmtpTls,
		sameSmtp,
		sendsPasswordUnencrypted,
		SMTP_TLS_MODES,
		type SmtpProvider,
		type SmtpSettings
	} from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';
	import RecipientsField from '../components/RecipientsField.svelte';
	import TextField from '../components/TextField.svelte';
	import { copyToClipboard } from './parts/security';

	const PROVIDERS: SmtpProvider[] = ['gmail', 'outlook_personal', 'outlook', 'custom'];
	const HOST_HINT = 'smtp.empresa.com';

	const store = app();
	const ownerId = $derived(store.account && store.canWrite ? accountId(store.account) : null);

	let saved = $state<SmtpSettings>(emptySmtp());
	let draft = $state<SmtpSettings>(emptySmtp());
	let provider = $state<SmtpProvider>('custom');
	let password = $state('');
	let testTo = $state('');
	let testSubject = $state('');
	let testBody = $state('');
	let testCc = $state<string[]>([]);
	let testBcc = $state<string[]>([]);
	const testRecipientsValid = $derived(recipientsValid(testCc.join(' ')) && recipientsValid(testBcc.join(' ')));
	/** The username the sender last followed (see followUsername). */
	let usernameBefore = '';
	let busy = $state(false);

	const dirty = $derived(!sameSmtp(draft, saved) || password !== '');
	const valid = $derived(isSmtpValid(draft));
	const configured = $derived(saved.host !== '');
	const isMicrosoft = $derived(provider === 'outlook_personal');
	/** The saved configuration is a connected Microsoft mailbox. */
	const connected = $derived(saved.authMethod === 'microsoft');
	/** A connected mailbox is fixed: another provider needs a disconnect first. */
	const mustDisconnect = $derived(connected && !isMicrosoft);
	const showTest = $derived(configured && (!isMicrosoft || connected));
	const saveBlocked = $derived(mustDisconnect);

	interface Pairing {
		session: MicrosoftConnectSession;
		left: number;
	}
	let pairing = $state<Pairing | null>(null);
	let pairMessage = $state<string | null>(null);
	let connecting = $state(false);
	let codeCopied = $state(false);
	let pollTimer: ReturnType<typeof setTimeout> | undefined;
	let tickTimer: ReturnType<typeof setInterval> | undefined;

	function stopPairing() {
		clearTimeout(pollTimer);
		clearInterval(tickTimer);
		pollTimer = undefined;
		tickTimer = undefined;
		pairing = null;
		codeCopied = false;
	}

	onDestroy(stopPairing);

	function endPairing(message: string) {
		stopPairing();
		pairMessage = message;
	}

	function schedulePoll(account: number, session: MicrosoftConnectSession) {
		pollTimer = setTimeout(() => void pollOnce(account, session), microsoftPollDelayMs(session.interval));
	}

	async function pollOnce(account: number, session: MicrosoftConnectSession) {
		if (pairing?.session.sessionId !== session.sessionId) return;
		const result = await store.attempt(store.api.pollMicrosoftSmtp(account, session.sessionId));
		// Cancelled, replaced or unmounted while the request was in flight.
		if (pairing?.session.sessionId !== session.sessionId) return;
		if ('error' in result) return endPairing(t('smtp.ms_failed'));
		const { status, smtp, message } = result.value;
		if (isPollActive(status)) return schedulePoll(account, session);
		if (status === 'connected') {
			stopPairing();
			if (smtp) show(smtp);
			else {
				const fresh = await store.attempt(store.api.getSmtp(account));
				if ('value' in fresh) show(fresh.value);
			}
			provider = 'outlook_personal';
			store.toastOk(t('toast.smtp_ms_connected'));
			return;
		}
		endPairing(message ?? t(`smtp.ms_${status}`));
	}

	async function startConnect() {
		if (ownerId === null || connecting) return;
		stopPairing();
		pairMessage = null;
		connecting = true;
		const result = await store.attempt(store.api.connectMicrosoftSmtp(ownerId));
		connecting = false;
		if ('error' in result) return;
		const session = result.value;
		const account = ownerId;
		pairing = { session, left: secondsLeft(session.expiresAt, Date.now()) };
		tickTimer = setInterval(() => {
			if (!pairing) return;
			const left = secondsLeft(pairing.session.expiresAt, Date.now());
			if (left <= 0) return endPairing(t('smtp.ms_expired'));
			pairing.left = left;
		}, 1000);
		schedulePoll(account, session);
	}

	async function copyCode() {
		if (!pairing) return;
		codeCopied = await copyToClipboard(navigator.clipboard, pairing.session.userCode);
		if (codeCopied) setTimeout(() => (codeCopied = false), 2000);
	}

	function askDisconnect() {
		store.confirm({
			title: t('confirm.smtp_ms_disconnect_title'),
			message: t('confirm.smtp_ms_disconnect_message', { email: saved.oauthEmail ?? saved.fromEmail }),
			confirmLabel: t('smtp.ms_disconnect'),
			onConfirm: async () => {
				const account = ownerId;
				if (account === null) return;
				const done = await store.take(store.api.disconnectMicrosoftSmtp(account).then(() => true));
				if (!done) return;
				const fresh = await store.attempt(store.api.getSmtp(account));
				show('value' in fresh ? fresh.value : emptySmtp());
				provider = 'outlook_personal';
				store.toastOk(t('toast.smtp_ms_disconnected'));
			}
		});
	}

	function show(smtp: SmtpSettings) {
		saved = smtp;
		draft = structuredClone($state.snapshot(smtp));
		provider = detectSmtpProvider(smtp);
		password = '';
		usernameBefore = smtp.username;
	}

	$effect(() => {
		const id = ownerId;
		stopPairing();
		pairMessage = null;
		if (id === null) return;
		let current = true;
		void store.attempt(store.api.getSmtp(id)).then((result) => {
			if (current && 'value' in result) show(result.value);
		});
		return () => {
			current = false;
		};
	});

	function usernameChanged(event: Event) {
		const next = (event.currentTarget as HTMLInputElement).value;
		draft.fromEmail = followUsername(draft.fromEmail, usernameBefore, next);
		usernameBefore = next;
	}

	function pick(next: SmtpProvider) {
		const leaving = provider === 'outlook_personal' && next === 'custom' && draft.host === SMTP_PRESETS.outlook_personal.host;
		provider = next;
		stopPairing();
		pairMessage = null;
		const applied = applySmtpPreset($state.snapshot(draft), next);
		draft = leaving ? { ...applied, host: '' } : applied;
	}

	async function save() {
		if (ownerId === null || busy || !valid || saveBlocked) return;
		busy = true;
		const result = await store.attempt(store.api.putSmtp(ownerId, $state.snapshot(draft), password));
		busy = false;
		if ('error' in result) return;
		show(result.value);
		store.toastOk(t('toast.smtp_saved'));
	}

	async function remove() {
		if (ownerId === null || busy) return;
		busy = true;
		const result = await store.attempt(store.api.deleteSmtp(ownerId));
		busy = false;
		if ('error' in result) return;
		show(emptySmtp());
		store.toastOk(t('toast.smtp_removed'));
	}

	async function sendTest() {
		if (ownerId === null || busy || dirty || !configured || !testRecipientsValid) return;
		busy = true;
		const result = await store.attempt(store.api.sendSmtpTest(ownerId, { to: testTo, subject: testSubject, body: testBody, cc: testCc, bcc: testBcc }));
		busy = false;
		if ('error' in result) return;
		store.toastOk(t('toast.smtp_test_sent'));
	}
</script>

{#snippet pairingPanel()}
	{#if pairing}
		<div class="pairing stack" aria-live="polite">
			<p>{t('smtp.ms_code_intro')}</p>
			<div class="code-row">
				<strong class="code" data-testid="ms-user-code">{pairing.session.userCode}</strong>
				<button type="button" class="btn" onclick={copyCode}>{codeCopied ? t('smtp.ms_copied') : t('smtp.ms_copy')}</button>
			</div>
			<p>
				<a href={pairing.session.verificationUri} target="_blank" rel="noopener noreferrer" class="link">{pairing.session.verificationUri}</a>
			</p>
			<p class="muted note">{t('smtp.ms_waiting')} {t('smtp.ms_expires_in', { time: formatCountdown(pairing.left) })}</p>
			<div class="row">
				<button type="button" class="btn" onclick={stopPairing}>{t('smtp.ms_cancel')}</button>
			</div>
		</div>
	{/if}
{/snippet}

{#if ownerId !== null}
	<section class="card">
		<h2 class="section-title">{t('smtp.title')}</h2>
		<p class="muted">{t('smtp.hint')}</p>
		<div class="stack">
			<div class="field">
				<label class="field-label" for="smtp-provider">{t('smtp.provider')}</label>
				<select id="smtp-provider" class="select" value={provider} onchange={(event) => pick(event.currentTarget.value as SmtpProvider)}>
					{#each PROVIDERS as option (option)}
						<option value={option}>{t(`smtp.provider_${option}`)}</option>
					{/each}
				</select>
			</div>
			{#if provider === 'gmail' || provider === 'outlook'}
				<p class="muted note">{icons.info} {t('smtp.app_password_hint')}</p>
			{:else if isMicrosoft}
				<p class="muted note">{icons.info} {t('smtp.ms_hint')}</p>
			{/if}
			{#if mustDisconnect}
				<p class="alert warning" role="alert">{icons.error} {t('smtp.ms_disconnect_first', { email: saved.oauthEmail ?? saved.fromEmail })}</p>
			{/if}
			{#if isMicrosoft && !connected && !saved.microsoftAvailable}
				<p class="alert warning" role="alert">{icons.error} {t('smtp.ms_unavailable')}</p>
			{:else if isMicrosoft && !connected}
				{#if pairing}
					{@render pairingPanel()}
				{:else}
					{#if pairMessage}
						<p class="alert warning" role="alert">{icons.error} {pairMessage}</p>
					{/if}
					<div class="row">
						<button type="button" class="btn btn-primary" disabled={connecting} onclick={startConnect}>
							{pairMessage ? t('smtp.ms_retry') : t('smtp.ms_connect')}
						</button>
					</div>
				{/if}
			{:else}
				{#if isMicrosoft}
					<p class="status" data-testid="ms-connected">{icons.ok} {t('smtp.ms_connected_as', { email: saved.oauthEmail ?? saved.fromEmail })}</p>
					{#if saved.oauthStatus === 'reconnect_required'}
						<p class="alert warning" role="alert">{icons.error} {t('smtp.ms_reconnect_required')}</p>
					{/if}
					{#if pairing}
						{@render pairingPanel()}
					{:else if pairMessage}
						<p class="alert warning" role="alert">{icons.error} {pairMessage}</p>
					{/if}
				{:else}
					<div class="grid-2">
						<TextField label={t('smtp.host')} bind:value={draft.host} placeholder={HOST_HINT} required autocomplete="off" />
						<div class="grid-2">
							<div class="field">
								<label class="field-label" for="smtp-port">{t('smtp.port')}<span class="required" aria-hidden="true">*</span></label>
								<input id="smtp-port" class="input" type="number" min="1" max="65535" step="1" bind:value={draft.port} required />
							</div>
							<div class="field">
								<label class="field-label" for="smtp-tls">{t('smtp.tls')}</label>
								<select id="smtp-tls" class="select" value={draft.tls} onchange={(event) => (draft.tls = parseSmtpTls(event.currentTarget.value))}>
									{#each SMTP_TLS_MODES as mode (mode)}
										<option value={mode}>{t(`smtp.tls_${mode}`)}</option>
									{/each}
								</select>
							</div>
						</div>
					</div>
					{#if sendsPasswordUnencrypted(draft)}
						<p class="alert warning" role="alert">{icons.error} {t('smtp.tls_none_warning')}</p>
					{/if}
					<div class="grid-2">
						<TextField label={t('smtp.username')} bind:value={draft.username} oninput={usernameChanged} autocomplete="off" />
						<div class="field">
							<label class="field-label" for="smtp-password">{t('smtp.password')}</label>
							<input
								id="smtp-password"
								class="input"
								type="password"
								autocomplete="new-password"
								bind:value={password}
								placeholder={saved.passwordSet ? t('smtp.password_saved') : ''}
							/>
							{#if saved.passwordSet}<span class="muted note">{t('smtp.password_keep')}</span>{/if}
						</div>
					</div>
				{/if}
				<div class="grid-2">
					{#if isMicrosoft}
						<div class="field">
							<span class="field-label">{t('smtp.from_email')}</span>
							<span>{draft.fromEmail}</span>
						</div>
					{:else}
						<div class="field">
							<TextField label={t('smtp.from_email')} type="email" bind:value={draft.fromEmail} required autocomplete="off" />
							<span class="muted note">{t('smtp.from_email_hint')}</span>
						</div>
					{/if}
					<TextField label={t('smtp.from_name')} bind:value={draft.fromName} autocomplete="off" />
				</div>
				<label class="checkbox"><input type="checkbox" bind:checked={draft.enabled} /> {t('smtp.enabled')}</label>
				<div class="row">
					<button type="button" class="btn btn-primary" disabled={!dirty || !valid || busy || saveBlocked} onclick={save}>{icons.save} {t('smtp.save')}</button>
					{#if isMicrosoft}
						<button type="button" class="btn" disabled={busy || connecting} onclick={startConnect}>{t('smtp.ms_reconnect')}</button>
						<button type="button" class="btn" disabled={busy} onclick={askDisconnect}>{t('smtp.ms_disconnect')}</button>
					{:else if configured}
						<button type="button" class="btn" disabled={busy} onclick={remove}>{t('smtp.remove')}</button>
					{/if}
				</div>
			{/if}
			{#if showTest}
				<fieldset class="test stack">
					<legend class="field-label">{t('smtp.test_title')}</legend>
					<div class="grid-2">
						<TextField label={t('smtp.test_to')} type="email" bind:value={testTo} placeholder={t('smtp.test_to_hint')} autocomplete="off" />
						<TextField label={t('smtp.test_subject')} bind:value={testSubject} placeholder={t('smtp.test_subject_hint')} maxlength={200} autocomplete="off" />
					</div>
					<div class="grid-2">
						<RecipientsField label={t('recipients.cc')} bind:value={testCc} />
						<RecipientsField label={t('recipients.bcc')} bind:value={testBcc} />
					</div>
					<div class="field">
						<label class="field-label" for="smtp-test-body">{t('smtp.test_body')}</label>
						<textarea id="smtp-test-body" class="textarea" rows="4" maxlength="10000" bind:value={testBody} placeholder={t('smtp.test_body_hint')}></textarea>
					</div>
					<div class="row">
						<button type="button" class="btn" disabled={busy || dirty || !testRecipientsValid} title={dirty ? t('smtp.save_first') : undefined} onclick={sendTest}>
							{t('smtp.test')}
						</button>
					</div>
				</fieldset>
			{/if}
		</div>
	</section>
{/if}

<style>
	p {
		margin: 0 0 var(--space-sm);
	}

	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		gap: var(--space-sm);
	}

	.pairing {
		padding: var(--space-sm);
		border: 1px solid var(--border);
		border-radius: var(--radius, 8px);
	}

	.code-row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-sm);
	}

	.code {
		font-family: ui-monospace, monospace;
		font-size: clamp(1.5rem, 8vw, 2.25rem);
		letter-spacing: 0.15em;
		overflow-wrap: anywhere;
	}

	.link,
	.status {
		overflow-wrap: anywhere;
	}

	.test {
		margin: 0;
		padding: var(--space-sm) 0 0;
		border: 0;
		border-top: 1px solid var(--border);
		min-width: 0;
	}
</style>
