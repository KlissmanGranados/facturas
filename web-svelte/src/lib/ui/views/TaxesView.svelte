<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { newTax, percent, type Tax } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import DataList, { type Column } from '../components/DataList.svelte';
	import EmptyState from '../components/EmptyState.svelte';
	import ErrorState from '../components/ErrorState.svelte';
	import Skeleton from '../components/Skeleton.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import { deleteTaxMessage } from './parts/forms';

	const QUICK_TAX_RATE = 16;

	const store = app();

	/** Creates the usual 16 % VAT, active and applied by default. */
	async function quickCreate() {
		const account = store.account;
		if (!account) return;
		const iva: Tax = { ...newTax(), name: t('taxes.quick_name'), rate: QUICK_TAX_RATE, isDefault: true };
		const saved = await store.take(store.taxService.save(account, iva));
		if (!saved) return;
		store.toastOk(t('toast.tax_created', { name: saved.name }));
		await store.reload();
	}

	const columns: Column<Tax>[] = $derived([
		{ id: 'name', label: t('taxes.col_tax'), cell: name, primary: true },
		{ id: 'rate', label: t('taxes.col_rate'), cell: rate, align: 'end' },
		{ id: 'default', label: t('taxes.col_default'), cell: isDefault },
		{ id: 'status', label: t('col.status'), cell: status },
		{ id: 'usage', label: t('taxes.col_used_in'), cell: usedIn }
	]);

	async function toggle(tax: Tax) {
		const account = store.account;
		if (!account) return;
		const updated: Tax = { ...$state.snapshot(tax), active: !tax.active };
		const saved = await store.take(store.taxService.save(account, updated));
		if (!saved) return;
		store.toastOk(t(updated.active ? 'toast.tax_activated' : 'toast.tax_deactivated', { name: saved.name }));
		await store.reload();
	}

	function askDelete(tax: Tax, usage: number) {
		const id = tax.id;
		if (id === null) return;
		store.confirm({
			title: t('taxes.delete'),
			message: deleteTaxMessage(tax.name, usage, t),
			confirmLabel: t('taxes.delete'),
			onConfirm: async () => {
				const account = store.account;
				if (!account) return;
				const done = await store.take(store.taxService.delete(account, id).then(() => true));
				if (!done) return;
				store.toastOk(t('toast.tax_deleted'));
				await store.reload();
			}
		});
	}
</script>

{#snippet name(tax: Tax)}<span class="strong">{tax.name}</span>{/snippet}
{#snippet rate(tax: Tax)}{percent(tax.rate)}{/snippet}
{#snippet isDefault(tax: Tax)}{t(tax.isDefault ? 'yes.' : 'no.')}{/snippet}
{#snippet status(tax: Tax)}
	{#if tax.active}
		<span class="badge success">{t('taxes.active')}</span>
	{:else}
		<span class="badge">{t('taxes.inactive')}</span>
	{/if}
{/snippet}
{#snippet usedIn(tax: Tax)}<span class="muted">{t('taxes.usage', { count: store.taxUsage.get(tax.id ?? 0) ?? 0 })}</span>{/snippet}
{#snippet rowActions(tax: Tax)}
	{#if store.canWrite}
		{@const usage = store.taxUsage.get(tax.id ?? 0) ?? 0}
		{@const toggleTip = t(tax.active ? 'taxes.deactivate_tip' : 'taxes.activate_tip')}
		<div class="row actions">
			<button type="button" class="btn btn-icon" title={t('taxes.edit')} aria-label={t('taxes.edit')} onclick={() => store.openTaxForm(tax)}><Icon name="edit" /></button>
			<button type="button" class="btn" title={toggleTip} onclick={() => toggle(tax)}>{#if tax.active}<Icon name="pause" /> {t('action.deactivate')}{:else}<Icon name="play" /> {t('action.activate')}{/if}</button>
			<button type="button" class="btn btn-icon danger apart" title={t('taxes.delete')} aria-label={t('taxes.delete')} onclick={() => askDelete(tax, usage)}><Icon name="delete" /></button>
		</div>
	{/if}
{/snippet}

<div class="page">
	<PageHeader title={t('nav.taxes')} subtitle={t('taxes.subtitle')}>
		{#snippet actions()}
			{#if store.canWrite}
				<button type="button" class="btn btn-primary" onclick={() => store.openTaxForm(null)}><Icon name="add" /> {t('taxes.new')}</button>
			{/if}
		{/snippet}
	</PageHeader>

	<section class="card">
		<p class="muted">{t('taxes.explanation')}</p>
	</section>

	<section class="card">
		<div class="row">
			<h2 class="section-title">{t('taxes.catalog')}</h2>
			{#if store.dataLoaded}<span class="badge accent">{store.taxes.length}</span>{/if}
		</div>
		{#if store.dataStatus === 'error'}
			<ErrorState onretry={() => store.retryLoad()} />
		{:else if !store.dataLoaded}
			<Skeleton rows={3} height="2.4em" />
		{:else if store.taxes.length === 0}
			<EmptyState
				icon="percent"
				title={t('taxes.empty_title')}
				message={t(store.canWrite ? 'taxes.empty_message' : 'taxes.empty_read_only')}
			/>
			{#if store.canWrite}
				<div class="quick">
					<button type="button" class="btn" onclick={quickCreate}><Icon name="add" /> {t('taxes.quick_create')}</button>
				</div>
			{/if}
		{:else}
			<DataList rows={store.taxes} key={(tax) => tax.id ?? 0} {columns} actions={store.canWrite ? rowActions : undefined} />
		{/if}
	</section>
</div>

<style>
	p {
		margin: 0;
	}

	.quick {
		display: flex;
		justify-content: center;
	}

	.strong {
		font-weight: 600;
	}

	.actions {
		gap: 4px;
		flex-wrap: nowrap;
	}

	/* Delete sits apart from the other actions so a slip does not hit it. */
	.apart {
		margin-left: var(--space-md);
	}
</style>
