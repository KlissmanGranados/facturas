<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { onMount } from 'svelte';
	import { accountId, type AccountAccess, type Grant } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import DataList, { type Column } from '../components/DataList.svelte';
	import EmptyState from '../components/EmptyState.svelte';
	import ErrorState from '../components/ErrorState.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import Skeleton from '../components/Skeleton.svelte';
	import TextField from '../components/TextField.svelte';
	import { focusFirstInvalid, requiredErrors, shortDate, type FieldErrors } from './parts/forms';

	const store = app();
	const shared = $derived(store.accounts.filter((account) => account.permission === 'read'));
	const activeId = $derived(store.account ? accountId(store.account) : null);
	let busy = $state(false);
	let errors = $state<FieldErrors>({});
	const FORM_ID = 'sharing-grant-form';

	const grantColumns: Column<Grant>[] = $derived([
		{ id: 'name', label: t('users.col_name'), cell: grantName, primary: true },
		{ id: 'username', label: t('login.username'), cell: grantUsername },
		{ id: 'since', label: t('sharing.col_since'), cell: grantSince }
	]);

	const sharedColumns: Column<AccountAccess>[] = $derived([
		{ id: 'name', label: t('users.col_name'), cell: ownerName, primary: true },
		{ id: 'username', label: t('login.username'), cell: ownerUsername }
	]);

	onMount(() => {
		void store.loadSharing();
	});

	async function grant(event: SubmitEvent) {
		event.preventDefault();
		if (busy) return;
		errors = requiredErrors({ username: store.sharing.username }, t('form.field_required'));
		if (Object.keys(errors).length > 0) {
			store.sharing.error = null;
			await focusFirstInvalid(document.getElementById(FORM_ID));
			return;
		}
		busy = true;
		try {
			const granted = await store.accountService.grant(store.sharing.username);
			store.sharing.username = '';
			store.sharing.error = null;
			store.toastOk(t('toast.access_granted', { name: granted.reader.displayName }));
			await store.loadSharing();
		} catch (error) {
			const text = store.fail(error);
			if (text) store.sharing.error = text;
		} finally {
			busy = false;
		}
	}

	function askRevoke(item: Grant) {
		store.confirm({
			title: t('sharing.revoke_title'),
			message: t('sharing.revoke_message', { name: item.reader.displayName }),
			confirmLabel: t('sharing.revoke'),
			onConfirm: async () => {
				const done = await store.take(store.accountService.revoke(item.reader.id).then(() => true));
				if (!done) return;
				store.toastOk(t('toast.access_revoked'));
				await store.loadSharing();
			}
		});
	}
</script>

{#snippet grantName(item: Grant)}<span class="strong">{item.reader.displayName}</span>{/snippet}
{#snippet grantUsername(item: Grant)}<span class="muted">{item.reader.username}</span>{/snippet}
{#snippet grantSince(item: Grant)}<span class="muted">{shortDate(item.createdAt)}</span>{/snippet}
{#snippet grantActions(item: Grant)}
	<button type="button" class="btn btn-danger" onclick={() => askRevoke(item)}>{t('sharing.revoke')}</button>
{/snippet}
{#snippet ownerName(account: AccountAccess)}<span class="strong">{account.owner.displayName}</span>{/snippet}
{#snippet ownerUsername(account: AccountAccess)}<span class="muted">{account.owner.username}</span>{/snippet}
{#snippet sharedActions(account: AccountAccess)}
	{#if activeId === accountId(account)}
		<span class="badge success">{t('sharing.opened')}</span>
	{:else}
		<button type="button" class="btn" onclick={() => store.switchAccount(accountId(account))}>{t('sharing.open')}</button>
	{/if}
{/snippet}

<div class="page">
	<PageHeader title={t('nav.sharing')} subtitle={t('sharing.subtitle')} />

	<section class="card">
		<h2 class="section-title">{t('sharing.grant_title')}</h2>
		<p class="muted">{t('sharing.grant_hint')}</p>
		<form id={FORM_ID} class="grant" novalidate onsubmit={grant}>
			<div class="username">
				<TextField label={t('login.username')} bind:value={store.sharing.username} bind:error={errors.username} placeholder={t('sharing.username_hint')} required />
			</div>
			<button type="submit" class="btn btn-primary" disabled={busy}><Icon name="share" /> {t('sharing.grant_action')}</button>
		</form>
		{#if store.sharing.error}
			<div class="alert" role="alert">{store.sharing.error}</div>
		{/if}
	</section>

	<section class="card">
		<div class="row">
			<h2 class="section-title">{t('sharing.readers_title')}</h2>
			{#if store.sharingLoaded}<span class="badge accent">{store.sharing.grants.length}</span>{/if}
		</div>
		{#if store.sharingStatus === 'error'}
			<ErrorState onretry={() => store.loadSharing()} />
		{:else if !store.sharingLoaded}
			<Skeleton rows={2} height="2.4em" />
		{:else if store.sharing.grants.length === 0}
			<EmptyState icon="readOnly" title={t('sharing.readers_empty_title')} message={t('sharing.readers_empty_message')} />
		{:else}
			<DataList rows={store.sharing.grants} key={(item) => item.reader.id} columns={grantColumns} actions={grantActions} />
		{/if}
	</section>

	<section class="card">
		<div class="row">
			<h2 class="section-title">{t('sharing.shared_title')}</h2>
			<span class="badge accent">{shared.length}</span>
		</div>
		<p class="muted">{t('sharing.shared_hint')}</p>
		{#if shared.length === 0}
			<EmptyState icon="people" title={t('sharing.shared_empty_title')} message={t('sharing.shared_empty_message')} />
		{:else}
			<DataList rows={shared} key={(account) => accountId(account)} columns={sharedColumns} actions={sharedActions} />
		{/if}
	</section>
</div>

<style>
	p {
		margin: 0 0 var(--space-sm);
	}

	.grant {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		gap: var(--space-sm) var(--space-md);
		margin-bottom: var(--space-sm);
	}

	.username {
		flex: 1 1 220px;
		max-width: 320px;
	}

	.strong {
		font-weight: 600;
	}
</style>
