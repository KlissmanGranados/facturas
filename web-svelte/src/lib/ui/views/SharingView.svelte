<script lang="ts">
	import { onMount } from 'svelte';
	import { accountId, type Grant } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';
	import EmptyState from '../components/EmptyState.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import TextField from '../components/TextField.svelte';
	import { shortDate } from './parts/forms';

	const store = app();
	const ready = $derived(store.sharing.username.trim() !== '');
	const shared = $derived(store.accounts.filter((account) => account.permission === 'read'));
	const activeId = $derived(store.account ? accountId(store.account) : null);
	let busy = $state(false);

	onMount(() => {
		void store.loadSharing();
	});

	async function grant(event: SubmitEvent) {
		event.preventDefault();
		if (!ready || busy) return;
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

<div class="page">
	<PageHeader title={t('nav.sharing')} subtitle={t('sharing.subtitle')} />

	<section class="card">
		<h2 class="section-title">{t('sharing.grant_title')}</h2>
		<p class="muted">{t('sharing.grant_hint')}</p>
		<form class="grant" novalidate onsubmit={grant}>
			<div class="username">
				<TextField label={t('login.username')} bind:value={store.sharing.username} placeholder={t('sharing.username_hint')} required />
			</div>
			<button type="submit" class="btn btn-primary" disabled={!ready || busy}>{icons.share} {t('sharing.grant_action')}</button>
		</form>
		{#if store.sharing.error}
			<div class="alert" role="alert">{store.sharing.error}</div>
		{/if}
	</section>

	<section class="card">
		<div class="row">
			<h2 class="section-title">{t('sharing.readers_title')}</h2>
			<span class="badge accent">{store.sharing.grants.length}</span>
		</div>
		{#if store.sharing.grants.length === 0}
			<EmptyState icon={icons.readOnly} title={t('sharing.readers_empty_title')} message={t('sharing.readers_empty_message')} />
		{:else}
			<div class="table-wrap">
				<table class="table">
					<thead>
						<tr>
							<th>{t('users.col_name')}</th>
							<th>{t('login.username')}</th>
							<th>{t('sharing.col_since')}</th>
							<th>{t('col.actions')}</th>
						</tr>
					</thead>
					<tbody>
						{#each store.sharing.grants as item (item.reader.id)}
							<tr>
								<td class="strong">{item.reader.displayName}</td>
								<td class="muted">{item.reader.username}</td>
								<td class="muted">{shortDate(item.createdAt)}</td>
								<td><button type="button" class="btn btn-danger" onclick={() => askRevoke(item)}>{t('sharing.revoke')}</button></td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	</section>

	<section class="card">
		<div class="row">
			<h2 class="section-title">{t('sharing.shared_title')}</h2>
			<span class="badge accent">{shared.length}</span>
		</div>
		<p class="muted">{t('sharing.shared_hint')}</p>
		{#if shared.length === 0}
			<EmptyState icon={icons.people} title={t('sharing.shared_empty_title')} message={t('sharing.shared_empty_message')} />
		{:else}
			<div class="table-wrap">
				<table class="table">
					<thead>
						<tr>
							<th>{t('users.col_name')}</th>
							<th>{t('login.username')}</th>
							<th>{t('col.actions')}</th>
						</tr>
					</thead>
					<tbody>
						{#each shared as account (accountId(account))}
							<tr>
								<td class="strong">{account.owner.displayName}</td>
								<td class="muted">{account.owner.username}</td>
								<td>
									{#if activeId === accountId(account)}
										<span class="badge success">{t('sharing.opened')}</span>
									{:else}
										<button type="button" class="btn" onclick={() => store.switchAccount(accountId(account))}>{t('sharing.open')}</button>
									{/if}
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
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
		width: 320px;
		max-width: 100%;
	}

	.strong {
		font-weight: 600;
	}
</style>
