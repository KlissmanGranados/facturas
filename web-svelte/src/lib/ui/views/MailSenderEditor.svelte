<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { onDestroy } from 'svelte';
	import {
		accountId,
		applySmtpPreset,
		detectSmtpProvider,
		emptyMailSenderDraft,
		followUsername,
		formatCountdown,
		hasMailSenderName,
		isMailSenderValid,
		isPollActive,
		microsoftPollDelayMs,
		parseSmtpTls,
		sameMailSender,
		secondsLeft,
		sendsPasswordUnencrypted,
		SMTP_PRESETS,
		SMTP_TLS_MODES,
		type MailSender,
		type MailSenderDraft,
		type MicrosoftConnectSession,
		type SmtpProvider
	} from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import Modal from '../components/Modal.svelte';
	import TextField from '../components/TextField.svelte';
	import { copyToClipboard } from './parts/security';

	interface Props {
		/** The sender being edited; null creates a new one. */
		sender: MailSender | null;
		/** Whether the server can pair personal Microsoft mailboxes. */
		microsoftAvailable: boolean;
		/** Something changed on the server: the list should reload. */
		onchange: () => void;
		onclose: () => void;
	}

	let { sender, microsoftAvailable, onchange, onclose }: Props = $props();

	const PROVIDERS: SmtpProvider[] = ['gmail', 'outlook_personal', 'outlook', 'custom'];
	const HOST_HINT = 'smtp.empresa.com';
	const FORM_ID = 'mail-sender-form';

	const store = app();
	const ownerId = $derived(store.account && store.canWrite ? accountId(store.account) : null);

	// The editor is mounted per sender: the props only seed the state.
	/* svelte-ignore state_referenced_locally */
	let saved = $state<MailSender | null>(sender);
	/* svelte-ignore state_referenced_locally */
	let draft = $state<MailSenderDraft>(sender ? structuredClone($state.snapshot(sender)) : emptyMailSenderDraft());
	/* svelte-ignore state_referenced_locally */
	let provider = $state<SmtpProvider>(sender ? detectSmtpProvider(sender) : 'custom');
	let password = $state('');
	/** The username the sender last followed (see followUsername). */
	/* svelte-ignore state_referenced_locally */
	let usernameBefore = sender?.username ?? '';
	let busy = $state(false);

	const dirty = $derived(saved === null || !sameMailSender(draft, saved) || password !== '');
	/* svelte-ignore state_referenced_locally */
	const pristine = JSON.stringify([$state.snapshot(draft), provider]);
	/** Whether the user changed something (a new sender is «dirty» to save from the start, but not to discard). */
	const touched = $derived(saved === null ? password !== '' || JSON.stringify([$state.snapshot(draft), provider]) !== pristine : dirty);
	/** Escape, the backdrop, the close button, Close and Back ask first when something was typed. */
	const requestClose = () => store.dismissForm(touched, onclose);
	const valid = $derived(isMailSenderValid(draft));
	const isMicrosoft = $derived(provider === 'outlook_personal');
	/** The saved sender has a connected Microsoft mailbox. */
	const connected = $derived(saved !== null && saved.authMethod === 'microsoft' && saved.oauthStatus !== null);
	/** A connected mailbox is fixed: another provider needs a disconnect first. */
	const mustDisconnect = $derived(connected && !isMicrosoft);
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

	/** Set when the editor is gone: an await that finishes afterwards must not start timers nothing would stop. */
	let destroyed = false;
	onDestroy(() => {
		destroyed = true;
		stopPairing();
	});

	function endPairing(message: string) {
		stopPairing();
		pairMessage = message;
	}

	function show(next: MailSender) {
		saved = next;
		draft = structuredClone($state.snapshot(next));
		provider = detectSmtpProvider(next);
		password = '';
		usernameBefore = next.username;
	}

	/** The server copy of a sender (after a disconnect, or a poll without the sender). */
	async function refresh(id: number): Promise<MailSender | null> {
		const list = await store.loadMailSenders();
		return list?.senders.find((item) => item.id === id) ?? null;
	}

	function schedulePoll(account: number, id: number, session: MicrosoftConnectSession) {
		if (destroyed) return;
		pollTimer = setTimeout(() => void pollOnce(account, id, session), microsoftPollDelayMs(session.interval));
	}

	async function pollOnce(account: number, id: number, session: MicrosoftConnectSession) {
		if (pairing?.session.sessionId !== session.sessionId) return;
		const result = await store.attempt(store.api.pollMicrosoftSender(account, id, session.sessionId));
		// Cancelled, replaced or unmounted while the request was in flight.
		if (pairing?.session.sessionId !== session.sessionId) return;
		if ('error' in result) return endPairing(t('smtp.ms_failed'));
		const { status, sender: connectedSender, message } = result.value;
		if (isPollActive(status)) return schedulePoll(account, id, session);
		if (status === 'connected') {
			stopPairing();
			const fresh = connectedSender ?? (await refresh(id));
			if (fresh) show(fresh);
			provider = 'outlook_personal';
			onchange();
			store.toastOk(t('toast.smtp_ms_connected'));
			return;
		}
		endPairing(message ?? t(`smtp.ms_${status}`));
	}

	/** Creates the sender first when it is new: the pairing belongs to a sender id. */
	async function startConnect() {
		if (ownerId === null || connecting || !hasMailSenderName(draft)) return;
		const account = ownerId;
		stopPairing();
		pairMessage = null;
		connecting = true;
		let id = saved?.id;
		if (id === undefined) {
			const microsoft: MailSenderDraft = { ...applySmtpPreset($state.snapshot(draft), 'outlook_personal'), authMethod: 'microsoft', enabled: false };
			const created = await store.attempt(store.api.createMailSender(account, microsoft, ''));
			if ('error' in created) {
				connecting = false;
				return;
			}
			show(created.value);
			id = created.value.id;
			onchange();
			if (destroyed) return;
		}
		const result = await store.attempt(store.api.connectMicrosoftSender(account, id));
		connecting = false;
		// Closed while the request was in flight: no countdown and no polling for a pairing nobody watches.
		if (destroyed || 'error' in result) return;
		const session = result.value;
		pairing = { session, left: secondsLeft(session.expiresAt, Date.now()) };
		tickTimer = setInterval(() => {
			if (!pairing) return;
			const left = secondsLeft(pairing.session.expiresAt, Date.now());
			if (left <= 0) return endPairing(t('smtp.ms_expired'));
			pairing.left = left;
		}, 1000);
		schedulePoll(account, id, session);
	}

	async function copyCode() {
		if (!pairing) return;
		codeCopied = await copyToClipboard(navigator.clipboard, pairing.session.userCode);
		if (codeCopied) setTimeout(() => (codeCopied = false), 2000);
	}

	function askDisconnect() {
		const current = saved;
		if (!current) return;
		store.confirm({
			title: t('confirm.smtp_ms_disconnect_title'),
			message: t('confirm.smtp_ms_disconnect_message', { email: current.oauthEmail ?? current.fromEmail }),
			confirmLabel: t('smtp.ms_disconnect'),
			onConfirm: async () => {
				const account = ownerId;
				if (account === null) return;
				const done = await store.take(store.api.disconnectMicrosoftSender(account, current.id).then(() => true));
				if (!done) return;
				const fresh = await refresh(current.id);
				if (fresh) show(fresh);
				provider = 'outlook_personal';
				onchange();
				store.toastOk(t('toast.smtp_ms_disconnected'));
			}
		});
	}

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

	async function save(event?: SubmitEvent) {
		event?.preventDefault();
		if (ownerId === null || busy || !valid || saveBlocked) return;
		busy = true;
		const body = $state.snapshot(draft);
		const result = await store.attempt(saved ? store.api.updateMailSender(ownerId, saved.id, body, password) : store.api.createMailSender(ownerId, body, password));
		busy = false;
		if ('error' in result) return;
		const wasNew = saved === null;
		show(result.value);
		onchange();
		store.toastOk(t('toast.smtp_saved'));
		if (wasNew) onclose();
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

<Modal title={t(saved ? 'mail_senders.edit_title' : 'mail_senders.new_title')} width={720} onclose={requestClose}>
	<form id={FORM_ID} class="stack" novalidate onsubmit={save}>
		<p class="muted note">{t('form.required_hint')}</p>
		<TextField label={t('mail_senders.name')} bind:value={draft.name} placeholder={t('mail_senders.name_hint')} required autocomplete="off" />
		<div class="field">
			<label class="field-label" for="smtp-provider">{t('smtp.provider')}</label>
			<select id="smtp-provider" class="select" value={provider} onchange={(event) => pick(event.currentTarget.value as SmtpProvider)}>
				{#each PROVIDERS as option (option)}
					<option value={option}>{t(`smtp.provider_${option}`)}</option>
				{/each}
			</select>
		</div>
		{#if provider === 'gmail' || provider === 'outlook'}
			<p class="muted note"><Icon name="info" /> {t('smtp.app_password_hint')}</p>
		{:else if isMicrosoft}
			<p class="muted note"><Icon name="info" /> {t('smtp.ms_hint')}</p>
		{/if}
		{#if mustDisconnect && saved}
			<p class="alert warning" role="alert"><Icon name="error" /> {t('smtp.ms_disconnect_first', { email: saved.oauthEmail ?? saved.fromEmail })}</p>
		{/if}
		{#if isMicrosoft && !connected && !microsoftAvailable}
			<p class="alert warning" role="alert"><Icon name="error" /> {t('smtp.ms_unavailable')}</p>
		{:else if isMicrosoft && !connected}
			{#if pairing}
				{@render pairingPanel()}
			{:else}
				{#if pairMessage}
					<p class="alert warning" role="alert"><Icon name="error" /> {pairMessage}</p>
				{/if}
				<div class="row">
					<button type="button" class="btn btn-primary" disabled={connecting || !hasMailSenderName(draft)} onclick={startConnect}>
						{pairMessage ? t('smtp.ms_retry') : t('smtp.ms_connect')}
					</button>
				</div>
			{/if}
		{:else}
			{#if isMicrosoft && saved}
				<p class="status" data-testid="ms-connected"><Icon name="ok" /> {t('smtp.ms_connected_as', { email: saved.oauthEmail ?? saved.fromEmail })}</p>
				{#if saved.oauthStatus === 'reconnect_required'}
					<p class="alert warning" role="alert"><Icon name="error" /> {t('smtp.ms_reconnect_required')}</p>
				{/if}
				{#if pairing}
					{@render pairingPanel()}
				{:else if pairMessage}
					<p class="alert warning" role="alert"><Icon name="error" /> {pairMessage}</p>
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
					<p class="alert warning" role="alert"><Icon name="error" /> {t('smtp.tls_none_warning')}</p>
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
							placeholder={saved?.passwordSet ? t('smtp.password_saved') : ''}
						/>
						{#if saved?.passwordSet}<span class="muted note">{t('smtp.password_keep')}</span>{/if}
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
			{#if isMicrosoft}
				<div class="row">
					<button type="button" class="btn" disabled={busy || connecting} onclick={startConnect}>{t('smtp.ms_reconnect')}</button>
					<button type="button" class="btn" disabled={busy} onclick={askDisconnect}>{t('smtp.ms_disconnect')}</button>
				</div>
			{/if}
		{/if}
	</form>

	{#snippet footer()}
		{#if !isMicrosoft || connected}
			<button type="submit" form={FORM_ID} class="btn btn-primary" disabled={!dirty || !valid || busy || saveBlocked}><Icon name="save" /> {t('smtp.save')}</button>
		{/if}
		<button type="button" class="btn" onclick={requestClose}>{t('action.close')}</button>
	{/snippet}
</Modal>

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
</style>
