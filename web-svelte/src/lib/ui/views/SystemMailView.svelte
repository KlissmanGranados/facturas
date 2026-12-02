<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { untrack } from 'svelte';
	import {
		isSystemMailValid,
		parseSmtpTls,
		sameSystemMail,
		sendsPasswordUnencrypted,
		SMTP_TLS_MODES,
		systemMailDraft,
		type SystemMail,
		type SystemMailDraft
	} from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import ErrorState from '../components/ErrorState.svelte';
	import ForbiddenNotice from '../components/ForbiddenNotice.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import Skeleton from '../components/Skeleton.svelte';
	import TextField from '../components/TextField.svelte';
	import { focusFirstInvalid, requiredErrors, type FieldErrors } from './parts/forms';
	import SystemMailTestModal from './SystemMailTestModal.svelte';

	const store = app();
	const FORM_ID = 'system-mail-form';

	let saved = $state<SystemMail | null>(null);
	let draft = $state<SystemMailDraft | null>(null);
	let status = $state<'loading' | 'ready' | 'error'>('loading');
	let password = $state('');
	let clearPassword = $state(false);
	let errors = $state<FieldErrors>({});
	let busy = $state(false);
	let testing = $state(false);

	// Only administrators configure the system mail; anyone else sees a notice.
	$effect(() => {
		if (store.isAdmin) untrack(() => void load());
	});

	async function load() {
		status = 'loading';
		const mail = await store.take(store.systemMailService.get());
		if (!mail) {
			status = 'error';
			return;
		}
		show(mail);
		status = 'ready';
	}

	function show(mail: SystemMail) {
		saved = mail;
		draft = systemMailDraft(mail);
		password = '';
		clearPassword = false;
	}

	const dirty = $derived(saved !== null && draft !== null && (!sameSystemMail(draft, systemMailDraft(saved)) || password !== '' || clearPassword));
	const secret = $derived({ password, clear: clearPassword });

	function stamp(timestamp: string): string {
		const date = new Date(timestamp);
		return Number.isNaN(date.getTime()) ? timestamp : date.toLocaleString(store.locale);
	}

	async function save(event?: SubmitEvent) {
		event?.preventDefault();
		if (!draft || busy) return;
		errors = requiredErrors({ host: draft.host, fromEmail: draft.fromEmail }, t('form.field_required'));
		if (Object.keys(errors).length === 0 && !isSystemMailValid(draft)) errors.fromEmail = t('system_mail.invalid');
		if (Object.keys(errors).length > 0) {
			await focusFirstInvalid(document.getElementById(FORM_ID));
			return;
		}
		busy = true;
		const result = await store.attempt(store.systemMailService.save($state.snapshot(draft), $state.snapshot(secret)));
		busy = false;
		if ('error' in result) {
			if (result.error) store.toastError(result.error);
			return;
		}
		show(result.value);
		store.toastOk(t('toast.system_mail_saved'));
	}
</script>

{#if store.isAdmin}
	<div class="page">
		<PageHeader title={t('nav.system_mail')} subtitle={t('system_mail.subtitle')} />

		{#if status === 'error'}
			<ErrorState onretry={load} />
		{:else if status === 'loading' || !draft || !saved}
			<section class="card"><Skeleton rows={4} height="2.4em" /></section>
		{:else}
			<section class="card">
				<h2 class="section-title">{t('system_mail.title')}</h2>
				<p class="muted">{t('system_mail.hint')}</p>
				{#if !saved.configured}
					<p class="alert warning" role="status" data-testid="system-mail-unconfigured"><Icon name="info" /> {t('system_mail.unconfigured')}</p>
				{/if}
				<form id={FORM_ID} class="stack" novalidate onsubmit={save} data-testid="system-mail-form">
					<div class="grid-2">
						<TextField label={t('smtp.host')} bind:value={draft.host} bind:error={errors.host} placeholder="smtp.empresa.com" required autocomplete="off" />
						<div class="grid-2">
							<div class="field">
								<label class="field-label" for="system-mail-port">{t('smtp.port')}<span class="required" aria-hidden="true">*</span></label>
								<input id="system-mail-port" class="input" type="number" min="1" max="65535" step="1" bind:value={draft.port} required />
							</div>
							<div class="field">
								<label class="field-label" for="system-mail-tls">{t('smtp.tls')}</label>
								<select id="system-mail-tls" class="select" value={draft.tls} onchange={(event) => draft && (draft.tls = parseSmtpTls(event.currentTarget.value))}>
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
						<TextField label={t('smtp.username')} bind:value={draft.username} autocomplete="off" />
						<div class="field">
							<label class="field-label" for="system-mail-password">{t('smtp.password')}</label>
							<input
								id="system-mail-password"
								class="input"
								type="password"
								autocomplete="new-password"
								disabled={clearPassword}
								bind:value={password}
								placeholder={saved.passwordSet && !clearPassword ? t('smtp.password_saved') : ''}
							/>
							{#if saved.passwordSet}
								<span class="muted note">{t('smtp.password_keep')}</span>
								<label class="checkbox"><input type="checkbox" data-testid="system-mail-clear-password" bind:checked={clearPassword} onchange={() => (password = '')} /> {t('system_mail.clear_password')}</label>
							{/if}
						</div>
					</div>
					<div class="grid-2">
						<div class="field">
							<TextField label={t('smtp.from_email')} type="email" bind:value={draft.fromEmail} bind:error={errors.fromEmail} required autocomplete="off" />
							<span class="muted note">{t('smtp.from_email_hint')}</span>
						</div>
						<TextField label={t('smtp.from_name')} bind:value={draft.fromName} autocomplete="off" />
					</div>
					<label class="checkbox"><input type="checkbox" data-testid="system-mail-enabled" bind:checked={draft.enabled} /> {t('system_mail.enabled')}</label>
					{#if saved.updatedAt}
						<p class="muted note" data-testid="system-mail-updated">{t('system_mail.updated_at', { date: stamp(saved.updatedAt) })}</p>
					{/if}
					<div class="actions">
						<button type="submit" class="btn btn-primary" disabled={busy || !dirty}><Icon name="save" /> {t('smtp.save')}</button>
						<button type="button" class="btn" data-testid="system-mail-test-open" onclick={() => (testing = true)}>{t('system_mail.test_action')}</button>
					</div>
				</form>
			</section>
		{/if}
	</div>
	{#if testing && draft}
		<SystemMailTestModal {draft} {secret} onclose={() => (testing = false)} />
	{/if}
{:else}
	<ForbiddenNotice />
{/if}

<style>
	p {
		margin: 0 0 var(--space-sm);
	}

	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-sm);
	}
</style>
