<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { onDestroy, tick } from 'svelte';
	import {
		accountId,
		emptyMailTemplateDraft,
		insertVariable,
		isMailTemplateValid,
		sameMailTemplate,
		unknownInDraft,
		type MailTemplate,
		type MailTemplateDraft,
		type MailTemplatePreview,
		type MailTemplateVariable
	} from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import Modal from '../components/Modal.svelte';
	import TextField from '../components/TextField.svelte';

	interface Props {
		/** The template being edited; null creates a new one. */
		template: MailTemplate | null;
		/** Something changed on the server: the list should reload. */
		onchange: () => void;
		onclose: () => void;
	}

	let { template, onchange, onclose }: Props = $props();

	const FORM_ID = 'mail-template-form';
	const PREVIEW_DELAY_MS = 400;

	const store = app();
	const ownerId = $derived(store.account && store.canWrite ? accountId(store.account) : null);

	// The editor is mounted per template: the props only seed the state.
	/* svelte-ignore state_referenced_locally */
	let saved = $state<MailTemplate | null>(template);
	/* svelte-ignore state_referenced_locally */
	let draft = $state<MailTemplateDraft>(template ? { name: template.name, subject: template.subject, body: template.body } : emptyMailTemplateDraft());
	let variables = $state<MailTemplateVariable[]>([]);
	let variablesLoaded = $state(false);
	let busy = $state(false);
	let preview = $state<MailTemplatePreview | null>(null);
	let previewError = $state<string | null>(null);
	/** The field the next inserted variable goes to: the last one that had the focus. */
	let target = $state<'subject' | 'body'>('body');
	let subjectEl = $state<HTMLInputElement>();
	let bodyEl = $state<HTMLTextAreaElement>();

	const catalog = $derived(variables.map((item) => item.name));
	// Until the catalog arrives nothing can be judged unknown.
	const unknown = $derived(variablesLoaded ? unknownInDraft(draft, catalog) : []);
	const dirty = $derived(saved === null || !sameMailTemplate(draft, saved));
	/* svelte-ignore state_referenced_locally */
	const pristine = JSON.stringify($state.snapshot(draft));
	/** Whether the user changed something (a new template is «dirty» to save from the start, but not to discard). */
	const touched = $derived(saved === null ? JSON.stringify($state.snapshot(draft)) !== pristine : dirty);
	/** Escape, the backdrop, the close button, Close and Back ask first when something was typed. */
	const requestClose = () => store.dismissForm(touched, onclose);
	const valid = $derived(variablesLoaded && isMailTemplateValid(draft, catalog));

	$effect(() => {
		const id = ownerId;
		if (id === null) return;
		let current = true;
		void store.attempt(store.api.listMailTemplateVariables(id)).then((result) => {
			if (!current || !('value' in result)) return;
			variables = result.value;
			variablesLoaded = true;
		});
		return () => {
			current = false;
		};
	});

	// Live preview with the example values, debounced; unknown names would be rejected (422), so they wait.
	let timer: ReturnType<typeof setTimeout> | undefined;
	let version = 0;
	$effect(() => {
		const id = ownerId;
		const subject = draft.subject;
		const body = draft.body;
		const blocked = unknown.length > 0;
		clearTimeout(timer);
		if (id === null || !variablesLoaded) return;
		if (blocked) {
			preview = null;
			previewError = null;
			return;
		}
		const mine = ++version;
		timer = setTimeout(async () => {
			const result = await store.attempt(store.api.previewMailTemplate(id, { subject, body }));
			if (mine !== version) return;
			if ('value' in result) {
				preview = result.value;
				previewError = null;
			} else {
				previewError = result.error;
			}
		}, PREVIEW_DELAY_MS);
	});

	onDestroy(() => {
		clearTimeout(timer);
		version++;
	});

	/** Puts `{{name}}` at the cursor (or over the selection) of the last focused field. */
	async function insert(name: string) {
		const field = target;
		const element = field === 'subject' ? subjectEl : bodyEl;
		if (!element) return;
		const current = draft[field];
		const start = element.selectionStart ?? current.length;
		const end = element.selectionEnd ?? start;
		const result = insertVariable(current, start, end, name);
		draft[field] = result.text;
		await tick();
		element.focus();
		element.setSelectionRange(result.cursor, result.cursor);
	}

	async function save(event?: SubmitEvent) {
		event?.preventDefault();
		if (ownerId === null || busy || !valid) return;
		busy = true;
		const body = $state.snapshot(draft);
		const result = await store.take(saved ? store.api.updateMailTemplate(ownerId, saved.id, body) : store.api.createMailTemplate(ownerId, body));
		busy = false;
		if (!result) return;
		onchange();
		store.toastOk(t('mail_templates.toast_saved'));
		onclose();
	}
</script>

<Modal title={t(saved ? 'mail_templates.edit_title' : 'mail_templates.new_title')} width={920} onclose={requestClose}>
	<div class="layout" data-testid="mail-template-editor">
		<form id={FORM_ID} class="stack main" novalidate onsubmit={save}>
			<p class="muted note">{t('form.required_hint')}</p>
			<TextField label={t('mail_templates.name')} bind:value={draft.name} placeholder={t('mail_templates.name_hint')} required autocomplete="off" data-testid="mail-template-name" />
			<div class="field">
				<label class="field-label" for="mail-template-subject">{t('mail_templates.subject')}<span class="required" aria-hidden="true">*</span></label>
				<input
					id="mail-template-subject"
					class="input"
					data-testid="mail-template-subject"
					bind:this={subjectEl}
					bind:value={draft.subject}
					placeholder={t('mail_templates.subject_hint')}
					autocomplete="off"
					onfocus={() => (target = 'subject')}
				/>
			</div>
			<div class="field">
				<label class="field-label" for="mail-template-body">{t('mail_templates.body')}</label>
				<textarea
					id="mail-template-body"
					class="textarea"
					rows="8"
					data-testid="mail-template-body"
					bind:this={bodyEl}
					bind:value={draft.body}
					placeholder={t('mail_templates.body_hint')}
					onfocus={() => (target = 'body')}
				></textarea>
			</div>
			{#if unknown.length > 0}
				<p class="error" role="alert" data-testid="mail-template-unknown">{t('mail_templates.unknown', { names: unknown.map((name) => `{{${name}}}`).join(', ') })}</p>
			{/if}

			<div class="preview" aria-live="polite" data-testid="mail-template-preview">
				<h3 class="small-title">{t('mail_templates.preview')}</h3>
				{#if preview}
					<p class="strong subject" data-testid="mail-template-preview-subject">{preview.subject}</p>
					<p class="muted bodytext" data-testid="mail-template-preview-body">{preview.body}</p>
					<p class="muted small">{t('mail_templates.preview_hint')}</p>
				{:else if previewError}
					<p class="muted small">{previewError}</p>
				{:else}
					<p class="muted small">{t('mail_templates.preview_empty')}</p>
				{/if}
			</div>
		</form>

		<aside class="variables" aria-labelledby="mail-template-variables-title" data-testid="mail-template-variables">
			<h3 class="small-title" id="mail-template-variables-title">{t('mail_templates.variables')}</h3>
			<p class="muted small">{t('mail_templates.variables_hint')}</p>
			<ul class="list">
				{#each variables as variable (variable.name)}
					<li>
						<button type="button" class="chip" data-testid="mail-template-variable" title={t('mail_templates.insert')} onclick={() => insert(variable.name)}>{`{{${variable.name}}}`}</button>
						<div class="small">{variable.description}</div>
						<div class="muted small">{t('mail_templates.example', { value: variable.example })}</div>
					</li>
				{/each}
			</ul>
		</aside>
	</div>
	{#snippet footer()}
		<button type="submit" form={FORM_ID} class="btn btn-primary" disabled={!dirty || !valid || busy}><Icon name="save" /> {t('mail_templates.save')}</button>
		<button type="button" class="btn" onclick={requestClose}>{t('action.close')}</button>
	{/snippet}
</Modal>

<style>
	p {
		margin: 0 0 var(--space-sm);
	}

	.layout {
		display: grid;
		grid-template-columns: minmax(0, 3fr) minmax(0, 2fr);
		gap: var(--space-md);
		align-items: start;
	}

	.main {
		min-width: 0;
	}

	.variables {
		min-width: 0;
		padding: var(--space-sm);
		border: 1px solid var(--border);
		border-radius: var(--radius-sm);
	}

	.small-title {
		margin: 0 0 var(--space-sm);
		font-size: 1rem;
	}

	.list {
		display: flex;
		flex-direction: column;
		gap: var(--space-sm);
		margin: 0;
		padding: 0;
		list-style: none;
	}

	.chip {
		max-width: 100%;
		padding: 2px 8px;
		border: 1px solid var(--border);
		border-radius: var(--radius-sm);
		background: transparent;
		color: inherit;
		font-family: ui-monospace, monospace;
		font-size: var(--font-sm);
		cursor: pointer;
		overflow-wrap: anywhere;
	}

	.list .small {
		overflow-wrap: anywhere;
	}

	.error {
		color: var(--danger);
	}

	.preview {
		padding: var(--space-sm);
		border: 1px dashed var(--border);
		border-radius: var(--radius-sm);
	}

	.subject,
	.bodytext {
		overflow-wrap: anywhere;
	}

	.bodytext {
		white-space: pre-wrap;
	}

	@media (max-width: 639px) {
		.layout {
			grid-template-columns: minmax(0, 1fr);
		}
	}
</style>
