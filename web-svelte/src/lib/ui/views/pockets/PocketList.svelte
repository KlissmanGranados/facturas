<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { newPocketDraft, type Pocket } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../../app.svelte';
	import EmptyState from '../../components/EmptyState.svelte';
	import ErrorState from '../../components/ErrorState.svelte';
	import Icon from '../../components/Icon.svelte';
	import PageHeader from '../../components/PageHeader.svelte';
	import Skeleton from '../../components/Skeleton.svelte';
	import { pocketPath } from '../../paths';
	import { pocketMoney } from './money';
	import PocketFormModal from './PocketFormModal.svelte';

	const store = app();
	let pockets = $state<Pocket[] | null>(null);
	let error = $state<string | null>(null);
	let creating = $state(false);

	onMount(() => void load());

	async function load() {
		const account = store.account;
		if (!account) return;
		error = null;
		try {
			const loaded = await store.pocketService.list(account);
			if (store.sameAccount(account)) pockets = loaded;
		} catch (failure) {
			if (store.sameAccount(account)) error = store.fail(failure);
		}
	}

	function created(pocket: Pocket) {
		creating = false;
		store.toastOk(t('pockets.saved'));
		void goto(pocketPath(pocket.id));
	}
</script>

{#snippet newButton()}
	<button type="button" class="btn btn-primary" onclick={() => (creating = true)}><Icon name="add" /> {t('pockets.new')}</button>
{/snippet}

<div class="page">
	<PageHeader title={t('nav.pockets')} subtitle={t('pockets.subtitle')}>
		{#snippet actions()}
			{#if store.canWrite}{@render newButton()}{/if}
		{/snippet}
	</PageHeader>

	{#if error}
		<ErrorState message={error} onretry={load} />
	{:else if pockets === null}
		<div class="card" aria-busy="true"><Skeleton width="60%" height="1.4em" /></div>
	{:else if pockets.length === 0}
		<EmptyState icon="money" title={t('pockets.empty_title')} message={t('pockets.empty_message')} />
	{:else}
		<ul class="pockets">
			{#each pockets as pocket (pocket.id)}
				<li>
					<a class="card pocket" href={pocketPath(pocket.id)} data-testid="pocket-card">
						<span class="name">{pocket.name}</span>
						{#if pocket.description}<span class="muted description">{pocket.description}</span>{/if}
						<span class="figures">
							<span class="muted small">{t('pockets.balance')} · {pocket.currencyCode}</span>
							<strong class="balance">{pocketMoney(pocket.balanceCents, pocket.currencyCode)}</strong>
							<span class="muted small">{t('pockets.movement_count', { count: pocket.movementCount })}</span>
						</span>
					</a>
				</li>
			{/each}
		</ul>
	{/if}
</div>

{#if creating}
	<PocketFormModal initial={newPocketDraft(store.settings.currencyCode)} currencyLocked={false} onsaved={created} onclose={() => (creating = false)} />
{/if}

<style>
	.pockets {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(260px, 100%), 1fr));
		gap: var(--space-md);
		margin: 0;
		padding: 0;
		list-style: none;
	}

	.pocket {
		display: flex;
		flex-direction: column;
		gap: var(--space-xs);
		height: 100%;
		color: inherit;
		text-decoration: none;
	}

	.pocket:hover {
		border-color: var(--accent);
	}

	.name {
		font-weight: 600;
		overflow-wrap: anywhere;
	}

	.description {
		display: -webkit-box;
		overflow: hidden;
		font-size: var(--font-sm);
		overflow-wrap: anywhere;
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 2;
		line-clamp: 2;
	}

	.figures {
		display: flex;
		flex-direction: column;
		margin-top: auto;
		padding-top: var(--space-sm);
	}

	.balance {
		font-size: 22px;
		font-variant-numeric: tabular-nums;
		overflow-wrap: anywhere;
	}

	.small {
		font-size: var(--font-xs);
	}
</style>
