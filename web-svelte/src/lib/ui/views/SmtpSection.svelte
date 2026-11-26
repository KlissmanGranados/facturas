<script lang="ts">
	import {
		accountId,
		applySmtpPreset,
		detectSmtpProvider,
		emptySmtp,
		followUsername,
		isSmtpValid,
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
	import TextField from '../components/TextField.svelte';

	const PROVIDERS: SmtpProvider[] = ['gmail', 'outlook', 'custom'];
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
	/** The username the sender last followed (see followUsername). */
	let usernameBefore = '';
	let busy = $state(false);

	const dirty = $derived(!sameSmtp(draft, saved) || password !== '');
	const valid = $derived(isSmtpValid(draft));
	const configured = $derived(saved.host !== '');

	function show(smtp: SmtpSettings) {
		saved = smtp;
		draft = structuredClone($state.snapshot(smtp));
		provider = detectSmtpProvider(smtp);
		password = '';
		usernameBefore = smtp.username;
	}

	$effect(() => {
		const id = ownerId;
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
		provider = next;
		draft = applySmtpPreset($state.snapshot(draft), next);
	}

	async function save() {
		if (ownerId === null || busy || !valid) return;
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
		if (ownerId === null || busy || dirty || !configured) return;
		busy = true;
		const result = await store.attempt(store.api.sendSmtpTest(ownerId, { to: testTo, subject: testSubject, body: testBody }));
		busy = false;
		if ('error' in result) return;
		store.toastOk(t('toast.smtp_test_sent'));
	}
</script>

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
			{#if provider !== 'custom'}
				<p class="muted note">{icons.info} {t('smtp.app_password_hint')}</p>
			{/if}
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
			<div class="grid-2">
				<div class="field">
					<TextField label={t('smtp.from_email')} type="email" bind:value={draft.fromEmail} required autocomplete="off" />
					<span class="muted note">{t('smtp.from_email_hint')}</span>
				</div>
				<TextField label={t('smtp.from_name')} bind:value={draft.fromName} autocomplete="off" />
			</div>
			<label class="checkbox"><input type="checkbox" bind:checked={draft.enabled} /> {t('smtp.enabled')}</label>
			<div class="row">
				<button type="button" class="btn btn-primary" disabled={!dirty || !valid || busy} onclick={save}>{icons.save} {t('smtp.save')}</button>
				{#if configured}
					<button type="button" class="btn" disabled={busy} onclick={remove}>{t('smtp.remove')}</button>
				{/if}
			</div>
			{#if configured}
				<fieldset class="test stack">
					<legend class="field-label">{t('smtp.test_title')}</legend>
					<div class="grid-2">
						<TextField label={t('smtp.test_to')} type="email" bind:value={testTo} placeholder={t('smtp.test_to_hint')} autocomplete="off" />
						<TextField label={t('smtp.test_subject')} bind:value={testSubject} placeholder={t('smtp.test_subject_hint')} maxlength={200} autocomplete="off" />
					</div>
					<div class="field">
						<label class="field-label" for="smtp-test-body">{t('smtp.test_body')}</label>
						<textarea id="smtp-test-body" class="textarea" rows="4" maxlength="10000" bind:value={testBody} placeholder={t('smtp.test_body_hint')}></textarea>
					</div>
					<div class="row">
						<button type="button" class="btn" disabled={busy || dirty} title={dirty ? t('smtp.save_first') : undefined} onclick={sendTest}>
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

	.test {
		margin: 0;
		padding: var(--space-sm) 0 0;
		border: 0;
		border-top: 1px solid var(--border);
		min-width: 0;
	}
</style>
