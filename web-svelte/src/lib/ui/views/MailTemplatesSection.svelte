<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { accountId, sortTemplates, type MailTemplate } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import DataList, { type Column } from '../components/DataList.svelte';
	import EmptyState from '../components/EmptyState.svelte';
	import MailTemplateEditor from './MailTemplateEditor.svelte';

	const store = app();
	const ownerId = $derived(store.account && store.canWrite ? accountId(store.account) : null);

	let list = $state<MailTemplate[] | null>(null);
	/** `null` creates; a template edits; undefined closes the editor. */
	let editing = $state<MailTemplate | null | undefined>(undefined);
	let busy = $state(false);
	const templates = $derived(list ? sortTemplates(list) : []);

	const columns: Column<MailTemplate>[] = $derived([
		{ id: 'name', label: t('mail_templates.col_name'), cell: nameCell, primary: true },
		{ id: 'subject', label: t('mail_templates.subject'), cell: subjectCell },
		{ id: 'status', label: t('mail_templates.col_status'), cell: statusCell }
	]);

	async function reload() {
		const next = await store.loadMailTemplates(true);
		if (next) list = next;
	}

	$effect(() => {
		const id = ownerId;
		if (id === null) {
			list = null;
			return;
		}
		let current = true;
		void store.loadMailTemplates(true).then((next) => {
			if (current && next) list = next;
		});
		return () => {
			current = false;
		};
	});

	async function makeDefault(template: MailTemplate) {
		if (ownerId === null || busy) return;
		busy = true;
		const done = await store.take(store.api.setDefaultMailTemplate(ownerId, template.id));
		busy = false;
		if (!done) return;
		await reload();
		store.toastOk(t('mail_templates.toast_default', { name: template.name }));
	}

	function askDelete(template: MailTemplate) {
		store.confirm({
			title: t('mail_templates.delete_title'),
			message: t('mail_templates.delete_message', { name: template.name }),
			confirmLabel: t('action.delete'),
			onConfirm: async () => {
				const account = ownerId;
				if (account === null) return;
				// A 409 (recurring templates still use it) is reported with the server's message.
				const done = await store.take(store.api.deleteMailTemplate(account, template.id).then(() => true));
				if (!done) return;
				await reload();
				store.toastOk(t('mail_templates.toast_deleted'));
			}
		});
	}
</script>

{#snippet nameCell(template: MailTemplate)}
	<div class="strong" data-testid="mail-template-row-name">{template.name}</div>
{/snippet}

{#snippet subjectCell(template: MailTemplate)}
	<span class="small subject">{template.subject}</span>
{/snippet}

{#snippet statusCell(template: MailTemplate)}
	{#if template.isDefault}
		<span class="badge accent">{t('mail_templates.badge_default')}</span>
	{/if}
{/snippet}

{#snippet rowActions(template: MailTemplate)}
	<div class="row actions">
		<button type="button" class="btn btn-icon" title={t('action.edit')} aria-label={t('action.edit')} onclick={() => (editing = template)}><Icon name="edit" /></button>
		{#if !template.isDefault}
			<button type="button" class="btn" disabled={busy} data-testid="mail-template-default" onclick={() => makeDefault(template)}>{t('mail_templates.make_default')}</button>
		{/if}
		<button type="button" class="btn btn-icon danger" title={t('action.delete')} aria-label={t('action.delete')} onclick={() => askDelete(template)}><Icon name="delete" /></button>
	</div>
{/snippet}

{#if ownerId !== null}
	<section class="card" data-testid="mail-templates">
		<div class="head">
			<div>
				<h2 class="section-title">{t('mail_templates.title')}</h2>
				<p class="muted">{t('mail_templates.hint')}</p>
			</div>
			<button type="button" class="btn btn-primary" data-testid="mail-template-add" onclick={() => (editing = null)}><Icon name="add" /> {t('mail_templates.add')}</button>
		</div>
		{#if list && templates.length === 0}
			<EmptyState icon="info" title={t('mail_templates.empty_title')} message={t('mail_templates.empty_message')} />
		{:else if list}
			<DataList rows={templates} key={(template) => template.id} {columns} actions={rowActions} />
		{/if}
	</section>

	{#if editing !== undefined}
		{#key editing?.id ?? 'new'}
			<MailTemplateEditor template={editing} onchange={reload} onclose={() => (editing = undefined)} />
		{/key}
	{/if}
{/if}

<style>
	p {
		margin: 0 0 var(--space-sm);
	}

	.head {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-start;
		justify-content: space-between;
		gap: var(--space-sm);
	}

	.subject {
		overflow-wrap: anywhere;
	}
</style>
