<script lang="ts">
	import { LOCALES, money, PRESET_CURRENCIES, type ThemeMode } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';
	import { currencyName, localeName } from '../labels';
	import PageHeader from '../components/PageHeader.svelte';
	import TextField from '../components/TextField.svelte';
	import SecuritySection from './SecuritySection.svelte';
	import MailSendersSection from './MailSendersSection.svelte';
	import MailTemplatesSection from './MailTemplatesSection.svelte';
	import { sameSettings } from './parts/forms';

	const PREVIEW_AMOUNT = 1234.56;
	const CODE_HINT = 'USD';
	const SYMBOL_HINT = '$';
	const DOCUMENT_HINT = 'J-12345678-9';
	const PHONE_HINT = '0261-0000000';
	const THEMES: [ThemeMode, string, string][] = [
		['dark', icons.moon, 'settings.theme_dark'],
		['light', icons.sun, 'settings.theme_light']
	];

	const store = app();
	const draft = $derived(store.settingsDraft);
	const dirty = $derived(!sameSettings(store.settingsDraft, store.settings));
	let busy = $state(false);

	function revert() {
		store.settingsDraft = structuredClone($state.snapshot(store.settings));
	}

	/** Saves the draft; the theme stays the user's own choice. */
	async function save() {
		const account = store.account;
		if (!account || busy) return;
		const settings = { ...$state.snapshot(store.settingsDraft), theme: store.ownSettings.theme };
		busy = true;
		const saved = await store.take(store.settingsService.save(account, settings));
		busy = false;
		if (!saved) return;
		store.applySavedSettings(saved);
		await store.reload();
		store.toastOk(t('toast.settings_saved'));
	}

	function pickCurrency(code: string, symbol: string) {
		store.settingsDraft.currencyCode = code;
		store.settingsDraft.currencySymbol = symbol;
	}
</script>

<div class="page">
	<PageHeader title={t('nav.settings')} subtitle={t('settings.subtitle')}>
		{#snippet actions()}
			{#if store.canWrite}
				<button type="button" class="btn btn-primary" disabled={!dirty || busy} onclick={save}>{icons.save} {t('settings.save')}</button>
				<button type="button" class="btn" disabled={!dirty} onclick={revert}>{t('settings.undo')}</button>
			{/if}
		{/snippet}
	</PageHeader>

	{#if !store.canWrite}
		<section class="card read-only">{icons.readOnly} {t('settings.read_only', { name: store.account?.owner.displayName ?? '' })}</section>
	{/if}

	<section class="card">
		<h2 class="section-title">{t('settings.appearance')}</h2>
		<p class="muted">{t('settings.theme_hint')}</p>
		<div class="choices">
			{#each THEMES as [mode, icon, key] (mode)}
				<button type="button" class="choice" aria-pressed={store.ownSettings.theme === mode} onclick={() => store.setTheme(mode)}>{icon} {t(key)}</button>
			{/each}
		</div>
	</section>

	<SecuritySection />

	<MailSendersSection />

	<MailTemplatesSection />

	<fieldset class="stack" disabled={!store.canWrite}>
		<section class="card">
			<h2 class="section-title">{t('settings.language')}</h2>
			<p class="muted">{t('settings.language_hint')}</p>
			<select class="select locale" aria-label={t('settings.language')} bind:value={draft.locale}>
				{#each LOCALES as option (option)}
					<option value={option}>{localeName(option)}</option>
				{/each}
			</select>
		</section>

		<section class="card">
			<h2 class="section-title">{t('sheet.currency')}</h2>
			<p class="muted">{t('settings.currency_hint')}</p>
			<p class="muted note">{icons.info} {t('settings.currency_note')}</p>
			<div class="choices">
				{#each PRESET_CURRENCIES as [code, symbol] (code)}
					<button
						type="button"
						class="choice"
						title={currencyName(code)}
						aria-pressed={draft.currencyCode === code && draft.currencySymbol === symbol}
						onclick={() => pickCurrency(code, symbol)}>{symbol}&nbsp;&nbsp;{code}</button
					>
				{/each}
			</div>
			<div class="currency">
				<div class="short"><TextField label={t('settings.code')} bind:value={draft.currencyCode} placeholder={CODE_HINT} required /></div>
				<div class="short"><TextField label={t('settings.symbol')} bind:value={draft.currencySymbol} placeholder={SYMBOL_HINT} required /></div>
				<div class="field">
					<span class="field-label">{t('editor.pane_preview')}</span>
					<span class="preview">{money(PREVIEW_AMOUNT, draft.currencySymbol)}</span>
				</div>
			</div>
		</section>

		<section class="card">
			<h2 class="section-title">{t('settings.issuer')}</h2>
			<p class="muted">{t('settings.issuer_hint')}</p>
			<div class="issuer stack">
				<div class="grid-2">
					<TextField label={t('field.name')} bind:value={draft.issuerName} placeholder={t('settings.issuer_name_hint')} />
					<TextField label={t('settings.issuer_document')} bind:value={draft.issuerDocument} placeholder={DOCUMENT_HINT} />
				</div>
				<TextField label={t('field.address')} bind:value={draft.issuerAddress} placeholder={t('settings.issuer_address_hint')} />
				<div class="grid-2">
					<TextField label={t('field.phone')} bind:value={draft.issuerPhone} placeholder={PHONE_HINT} />
					<TextField label={t('field.email')} bind:value={draft.issuerEmail} placeholder={t('settings.issuer_email_hint')} />
				</div>
			</div>
		</section>
	</fieldset>
</div>

<style>
	p {
		margin: 0 0 var(--space-sm);
	}

	fieldset {
		border: 0;
		padding: 0;
		margin: 0;
		min-width: 0;
	}

	fieldset:disabled .card {
		opacity: 0.7;
	}

	.read-only {
		color: var(--warning);
	}

	.note {
		font-size: 12.5px;
	}

	.choices {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-sm);
	}

	.choice {
		min-width: 110px;
		min-height: 36px;
		padding: 0 14px;
		border-radius: var(--radius-md);
		border: 1px solid var(--border);
		background: var(--surface-alt);
		color: var(--text-muted);
		font: inherit;
		cursor: pointer;
	}

	.choice[aria-pressed='true'] {
		border: 1.5px solid var(--accent);
		background: var(--accent-soft);
		color: var(--text);
	}

	.choice:disabled {
		cursor: default;
	}

	.locale {
		width: 100%;
		max-width: 200px;
	}

	.currency {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-start;
		gap: var(--space-sm) var(--space-md);
		margin-top: var(--space-md);
	}

	.short {
		width: 100%;
		max-width: 120px;
	}

	.preview {
		font-size: 20px;
		font-weight: 700;
		color: var(--accent-hover);
	}

	.issuer {
		max-width: 720px;
		margin-top: var(--space-sm);
	}
</style>
