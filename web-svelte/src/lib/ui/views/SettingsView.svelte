<script lang="ts">
	import { onMount } from 'svelte';
	import Icon from '#lib/ui/components/Icon.svelte';
	import { CURRENCY_CODE_MAX_LENGTH, LOCALES, money, PRESET_CURRENCIES, type ThemeMode } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import type { IconName } from '#lib/ui/components/icon-paths';
	import { currencyName, localeName } from '../labels';
	import PageHeader from '../components/PageHeader.svelte';
	import TextField from '../components/TextField.svelte';
	import SaveBar from '../components/SaveBar.svelte';
	import SecuritySection from './SecuritySection.svelte';
	import MailSendersSection from './MailSendersSection.svelte';
	import MailTemplatesSection from './MailTemplatesSection.svelte';
	import { sameSettings } from './parts/forms';

	const PREVIEW_AMOUNT = 1234.56;
	const CODE_HINT = 'USD';
	const SYMBOL_HINT = '$';
	const DOCUMENT_HINT = 'J-12345678-9';
	const PHONE_HINT = '0261-0000000';
	const THEMES: [ThemeMode, IconName, string][] = [
		['dark', 'moon', 'settings.theme_dark'],
		['light', 'sun', 'settings.theme_light']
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

	/** Sections of the page, in order; the index links to them and the scrollspy marks the current one. */
	const SECTIONS = $derived([
		{ id: 'appearance', label: t('settings.appearance') },
		{ id: 'issuer', label: t('settings.issuer') },
		{ id: 'security', label: t('security.title') },
		{ id: 'mail-senders', label: t('smtp.title') },
		{ id: 'mail-templates', label: t('mail_templates.title') },
		{ id: 'language', label: t('settings.language') },
		{ id: 'currency', label: t('sheet.currency') }
	]);
	/** Ids of the sections that rendered something (some sections only exist for certain users). */
	let present = $state<string[]>([]);
	const entries = $derived(SECTIONS.filter((section) => present.includes(section.id)));
	let active = $state('');
	/** The section the person just jumped to; it wins over the scrollspy until they scroll by hand. */
	let pinned = '';

	onMount(() => {
		const targets = () => SECTIONS.map((section) => document.getElementById(section.id)).filter((node): node is HTMLElement => node !== null);
		const visible = new Set<string>();
		/** The section in view; at the very bottom the last one wins, since a short last section never reaches the top. */
		const update = () => {
			if (pinned) return;
			const atBottom = window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 2;
			const shown = SECTIONS.map((section) => section.id).filter((id) => visible.has(id));
			const last = SECTIONS.map((section) => section.id).filter((id) => present.includes(id)).at(-1);
			const current = atBottom ? (last ?? shown.at(-1)) : shown[0];
			if (current) active = current;
		};
		const spy = new IntersectionObserver(
			(changes) => {
				for (const change of changes) {
					if (change.isIntersecting) visible.add(change.target.id);
					else visible.delete(change.target.id);
				}
				update();
			},
			{ rootMargin: '-120px 0px -55% 0px' }
		);
		const sizes = new ResizeObserver(() => {
			present = targets()
				.filter((node) => node.offsetHeight > 0)
				.map((node) => node.id);
		});
		for (const node of targets()) {
			spy.observe(node);
			sizes.observe(node);
		}
		const release = () => (pinned = '');
		window.addEventListener('wheel', release, { passive: true });
		window.addEventListener('touchmove', release, { passive: true });
		window.addEventListener('keydown', release);
		window.addEventListener('scroll', update, { passive: true });
		return () => {
			window.removeEventListener('scroll', update);
			spy.disconnect();
			sizes.disconnect();
			window.removeEventListener('wheel', release);
			window.removeEventListener('touchmove', release);
			window.removeEventListener('keydown', release);
		};
	});

	function jump(event: MouseEvent, id: string) {
		event.preventDefault();
		const target = document.getElementById(id);
		if (!target) return;
		pinned = id;
		active = id;
		const calm = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
		target.scrollIntoView({ behavior: calm ? 'auto' : 'smooth', block: 'start' });
	}

	let barHeight = $state(0);
	const showBar = $derived(store.canWrite && dirty);
</script>

<div class="page" class:with-save-bar={showBar} style:--save-bar-h="{barHeight}px">
	<PageHeader title={t('nav.settings')} subtitle={t('settings.subtitle')} />

	{#if !store.canWrite}
		<section class="card read-only"><Icon name="readOnly" /> {t('settings.read_only', { name: store.account?.owner.displayName ?? '' })}</section>
	{/if}

	<div class="layout">
		<nav class="index" aria-label={t('settings.sections')}>
			{#each entries as entry (entry.id)}
				<a href="#{entry.id}" class="index-link" aria-current={active === entry.id ? 'true' : undefined} onclick={(event) => jump(event, entry.id)}>{entry.label}</a>
			{/each}
		</nav>
		<div class="content stack">
		<section class="card" id="appearance">
			<h2 class="section-title">{t('settings.appearance')}</h2>
			<p class="muted">{t('settings.theme_hint')}</p>
			<div class="choices">
				{#each THEMES as [mode, icon, key] (mode)}
					<button type="button" class="choice" aria-pressed={store.ownSettings.theme === mode} onclick={() => store.setTheme(mode)}><Icon name={icon} /> {t(key)}</button>
				{/each}
			</div>
		</section>

		<fieldset class="stack" disabled={!store.canWrite}>
			<section class="card" id="issuer">
				<h2 class="section-title">{t('settings.issuer')}</h2>
				<p class="muted">{t('settings.issuer_hint')}</p>
				<p class="muted note save-note">{t('settings.saved_with_bar')}</p>
				<div class="issuer stack">
					<div class="grid-2">
						<TextField label={t('field.name')} bind:value={draft.issuerName} placeholder={t('settings.issuer_name_hint')} />
						<TextField label={t('settings.issuer_document')} bind:value={draft.issuerDocument} placeholder={DOCUMENT_HINT} />
					</div>
					<TextField label={t('field.address')} bind:value={draft.issuerAddress} multiline rows={3} placeholder={t('settings.issuer_address_hint')} />
					<div class="grid-2">
						<TextField label={t('field.phone')} bind:value={draft.issuerPhone} placeholder={PHONE_HINT} />
						<TextField label={t('field.email')} bind:value={draft.issuerEmail} placeholder={t('settings.issuer_email_hint')} />
					</div>
				</div>
			</section>
		</fieldset>

		<div id="security" class="anchor"><SecuritySection /></div>

		<div id="mail-senders" class="anchor"><MailSendersSection /></div>

		<div id="mail-templates" class="anchor"><MailTemplatesSection /></div>

		<fieldset class="stack" disabled={!store.canWrite}>
			<section class="card" id="language">
				<h2 class="section-title">{t('settings.language')}</h2>
				<p class="muted">{t('settings.language_hint')}</p>
				<p class="muted note save-note">{t('settings.saved_with_bar')}</p>
				<select class="select locale" aria-label={t('settings.language')} bind:value={draft.locale}>
					{#each LOCALES as option (option)}
						<option value={option}>{localeName(option)}</option>
					{/each}
				</select>
			</section>

			<section class="card" id="currency">
				<h2 class="section-title">{t('sheet.currency')}</h2>
				<p class="muted">{t('settings.currency_hint')}</p>
				<p class="muted note"><Icon name="info" /> {t('settings.currency_note')}</p>
				<p class="muted note save-note">{t('settings.saved_with_bar')}</p>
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
					<div class="short"><TextField label={t('settings.code')} bind:value={draft.currencyCode} placeholder={CODE_HINT} maxlength={CURRENCY_CODE_MAX_LENGTH} required /></div>
					<div class="short"><TextField label={t('settings.symbol')} bind:value={draft.currencySymbol} placeholder={SYMBOL_HINT} required /></div>
					<div class="field">
						<span class="field-label">{t('editor.pane_preview')}</span>
						<span class="preview">{money(PREVIEW_AMOUNT, draft.currencySymbol)}</span>
					</div>
				</div>
			</section>
		</fieldset>
		</div>
	</div>
</div>

{#if showBar}
	<SaveBar bind:height={barHeight} {busy} onsave={save} onundo={revert} />
{/if}

<style>
	/* Room for the fixed save bar (24px offset on desktop; above the bottom nav on mobile) so the last field scrolls clear of it. */
	.with-save-bar {
		padding-bottom: calc(var(--save-bar-h) + 48px);
	}

	@media (max-width: 899px) {
		.with-save-bar {
			padding-bottom: calc(var(--save-bar-h) + var(--space-md));
		}
	}

	p {
		margin: 0 0 var(--space-sm);
	}

	.layout {
		display: flex;
		flex-direction: column;
		gap: var(--space-md);
		min-width: 0;
	}

	.content {
		min-width: 0;
	}

	.anchor:empty {
		display: none;
	}

	/* Phones: a sticky, horizontally scrollable row of chips under the app header. */
	.index {
		position: sticky;
		top: var(--nav-height);
		z-index: 20;
		display: flex;
		gap: var(--space-sm);
		overflow-x: auto;
		padding: var(--space-sm) 0;
		background: var(--bg);
		scrollbar-width: none;
	}

	.index::-webkit-scrollbar {
		display: none;
	}

	.index-link {
		flex: none;
		display: inline-flex;
		align-items: center;
		min-height: 44px;
		padding: 0 14px;
		border-radius: var(--radius-md);
		border: 1px solid var(--border);
		background: var(--surface-alt);
		color: var(--text-muted);
		text-decoration: none;
		white-space: nowrap;
	}

	.index-link[aria-current='true'] {
		border-color: var(--accent);
		background: var(--accent-soft);
		color: var(--text);
	}

	.index-link:hover {
		color: var(--text);
	}

	.anchor,
	.content :global(section[id]) {
		scroll-margin-top: calc(var(--nav-height) + 72px);
	}

	/* Desktop: the index becomes a sticky side list. */
	@media (min-width: 900px) {
		.layout {
			display: grid;
			grid-template-columns: 200px minmax(0, 1fr);
			align-items: start;
			gap: var(--space-lg);
		}

		.index {
			top: calc(var(--nav-height) + var(--space-md));
			flex-direction: column;
			gap: 2px;
			overflow: visible;
			padding: 0;
			background: transparent;
		}

		.index-link {
			min-height: 36px;
			border: 0;
			border-left: 2px solid var(--border);
			border-radius: 0;
			background: transparent;
		}

		.index-link[aria-current='true'] {
			border-left-color: var(--accent);
			background: var(--accent-soft);
		}

		.anchor,
		.content :global(section[id]) {
			scroll-margin-top: calc(var(--nav-height) + var(--space-md));
		}
	}

	@media (prefers-reduced-motion: no-preference) {
		.index-link {
			transition: background-color 0.15s;
		}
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

	@media (pointer: coarse), (max-width: 899px) {
		.choice {
			min-height: 44px;
		}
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
