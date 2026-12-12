<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import {
		accountId,
		detectSmtpProvider,
		senderBadges,
		senderIdentity,
		sortSenders,
		type MailSender,
		type MailSenderList
	} from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import DataList, { type Column } from '../components/DataList.svelte';
	import EmptyState from '../components/EmptyState.svelte';
	import MailSenderEditor from './MailSenderEditor.svelte';
	import MailSenderTestModal from './MailSenderTestModal.svelte';

	const store = app();
	const ownerId = $derived(store.account && store.canWrite ? accountId(store.account) : null);

	let list = $state<MailSenderList | null>(null);
	/** `null` creates; a sender edits; undefined closes the editor. */
	let editing = $state<MailSender | null | undefined>(undefined);
	let testing = $state<MailSender | null>(null);
	let busy = $state(false);
	const senders = $derived(list ? sortSenders(list.senders) : []);

	const badgeKeys = {
		default: 'mail_senders.badge_default',
		reconnect_required: 'mail_senders.badge_reconnect',
		disabled: 'mail_senders.badge_disabled'
	} as const;

	const columns: Column<MailSender>[] = $derived([
		{ id: 'name', label: t('mail_senders.col_name'), cell: nameCell, primary: true },
		{ id: 'provider', label: t('smtp.provider'), cell: providerCell },
		{ id: 'status', label: t('mail_senders.col_status'), cell: statusCell }
	]);

	async function reload() {
		const next = await store.loadMailSenders(true);
		if (next) list = next;
	}

	$effect(() => {
		const id = ownerId;
		if (id === null) {
			list = null;
			return;
		}
		let current = true;
		void store.loadMailSenders(true).then((next) => {
			if (current && next) list = next;
		});
		return () => {
			current = false;
		};
	});

	async function makeDefault(sender: MailSender) {
		if (ownerId === null || busy) return;
		busy = true;
		const done = await store.take(store.api.setDefaultMailSender(ownerId, sender.id));
		busy = false;
		if (!done) return;
		await reload();
		store.toastOk(t('mail_senders.toast_default', { name: sender.name }));
	}

	function askDelete(sender: MailSender) {
		store.confirm({
			title: t('mail_senders.delete_title'),
			message: t('mail_senders.delete_message', { name: sender.name }),
			confirmLabel: t('action.delete'),
			onConfirm: async () => {
				const account = ownerId;
				if (account === null) return;
				// A 409 (templates still use it) is reported with the server's message.
				const done = await store.take(store.api.deleteMailSender(account, sender.id).then(() => true));
				if (!done) return;
				await reload();
				store.toastOk(t('toast.smtp_removed'));
			}
		});
	}
</script>

{#snippet nameCell(sender: MailSender)}
	{@const identity = senderIdentity(sender)}
	<div class="strong" data-testid="mail-sender-name">{sender.name}</div>
	{#if identity.email}
		<div class="muted small identity">{identity.kind === 'connected' ? t('smtp.ms_connected_as', { email: identity.email }) : identity.email}</div>
	{/if}
{/snippet}

{#snippet providerCell(sender: MailSender)}
	<span class="small">{t(`smtp.provider_${detectSmtpProvider(sender)}`)}</span>
{/snippet}

{#snippet statusCell(sender: MailSender)}
	<div class="badges">
		{#each senderBadges(sender) as badge (badge)}
			<span class="badge" class:accent={badge === 'default'}>{t(badgeKeys[badge])}</span>
		{/each}
	</div>
{/snippet}

{#snippet rowActions(sender: MailSender)}
	<div class="row actions">
		<button type="button" class="btn btn-icon" title={t('action.edit')} aria-label={t('action.edit')} onclick={() => (editing = sender)}><Icon name="edit" /></button>
		{#if !sender.isDefault}
			<button type="button" class="btn" disabled={busy} data-testid="mail-sender-default" onclick={() => makeDefault(sender)}>{t('mail_senders.make_default')}</button>
		{/if}
		<button type="button" class="btn" data-testid="mail-sender-test-open" onclick={() => (testing = sender)}>{t('mail_senders.test')}</button>
		<button type="button" class="btn btn-icon danger" title={t('action.delete')} aria-label={t('action.delete')} onclick={() => askDelete(sender)}><Icon name="delete" /></button>
	</div>
{/snippet}

{#if ownerId !== null}
	<section class="card" data-testid="mail-senders">
		<div class="head">
			<div>
				<h2 class="section-title">{t('smtp.title')}</h2>
				<p class="muted">{t('smtp.hint')}</p>
			</div>
			<button type="button" class="btn btn-primary" data-testid="mail-sender-add" onclick={() => (editing = null)}><Icon name="add" /> {t('mail_senders.add')}</button>
		</div>
		{#if list && senders.length === 0}
			<EmptyState icon="info" title={t('mail_senders.empty_title')} message={t('mail_senders.empty_message')} />
		{:else if list}
			<DataList rows={senders} key={(sender) => sender.id} {columns} actions={rowActions} />
		{/if}
	</section>

	{#if editing !== undefined}
		{#key editing?.id ?? 'new'}
			<MailSenderEditor sender={editing} microsoftAvailable={list?.microsoftAvailable ?? false} onchange={reload} onclose={() => (editing = undefined)} />
		{/key}
	{/if}
	{#if testing}
		<MailSenderTestModal sender={testing} onclose={() => (testing = null)} />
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

	.badges {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-xs, 4px);
	}

	.identity {
		overflow-wrap: anywhere;
	}
</style>
