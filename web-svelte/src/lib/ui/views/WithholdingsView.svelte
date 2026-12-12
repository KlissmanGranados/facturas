<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { money, percent, rate as formatRate, type Withholding } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app, pendingKey } from '../app.svelte';
	import { icons } from '../icons';
	import DataList, { type Column } from '../components/DataList.svelte';
	import EmptyState from '../components/EmptyState.svelte';
	import ErrorState from '../components/ErrorState.svelte';
	import Skeleton from '../components/Skeleton.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import { deleteWithholdingMessage } from './parts/forms';

	const store = app();

	const columns: Column<Withholding>[] = $derived([
		{ id: 'name', label: t('withholdings.col_withholding'), cell: name, primary: true },
		{ id: 'rate', label: t('withholdings.col_rate'), cell: rate, align: 'end' },
		{ id: 'base', label: t('withholdings.col_base'), cell: base },
		{ id: 'subtrahend', label: t('withholdings.col_subtrahend'), cell: subtrahend, align: 'end' },
		{ id: 'default', label: t('withholdings.col_default'), cell: isDefault },
		{ id: 'status', label: t('col.status'), cell: status },
		{ id: 'usage', label: t('withholdings.col_used_in'), cell: usedIn }
	]);

	async function toggle(withholding: Withholding) {
		const account = store.account;
		if (!account) return;
		const updated: Withholding = { ...$state.snapshot(withholding), active: !withholding.active };
		await store.runOnce(pendingKey.action('withholding-toggle', withholding.id ?? 0), async () => {
			const saved = await store.take(store.saveWithholding(account, updated));
			if (!saved) return;
			store.toastOk(t(updated.active ? 'toast.withholding_activated' : 'toast.withholding_deactivated', { name: saved.name }));
		});
	}

	function askDelete(withholding: Withholding, usage: number) {
		const id = withholding.id;
		if (id === null) return;
		store.confirm({
			title: t('withholdings.delete'),
			message: deleteWithholdingMessage(withholding.name, usage, t),
			confirmLabel: t('withholdings.delete'),
			onConfirm: async () => {
				const account = store.account;
				if (!account) return;
				const done = await store.take(store.deleteWithholding(account, id).then(() => true));
				if (!done) return;
				store.toastOk(t('toast.withholding_deleted'));
			}
		});
	}

	/** `Sobre IVA` for a withholding on one tax; its name is not known once the tax was deleted. */
	function baseLabel(withholding: Withholding): string {
		if (withholding.base === 'taxes') return t('withholdings.base_taxes');
		if (withholding.base !== 'tax') return t('withholdings.base_subtotal');
		const tax = store.taxes.find((item) => item.id === withholding.baseTaxId);
		return tax ? t('withholdings.base_tax_named', { tax: tax.name }) : t('withholdings.base_tax_deleted');
	}
</script>

{#snippet name(withholding: Withholding)}<span class="strong">{withholding.name}</span>{/snippet}
{#snippet rate(withholding: Withholding)}{percent(withholding.rate)}{/snippet}
{#snippet base(withholding: Withholding)}<span class="muted">{baseLabel(withholding)}</span>{/snippet}
{#snippet subtrahend(withholding: Withholding)}
	<span class="muted">{withholding.subtrahendKind === 'tax_unit_factor' ? t('withholdings.subtrahend_tax_unit_list', { factor: formatRate(withholding.subtrahendFactor ?? 0) }) : (withholding.subtrahend ?? 0) > 0 ? money(withholding.subtrahend ?? 0, withholding.subtrahendCurrencySymbol ?? withholding.subtrahendCurrencyCode ?? '') : icons.emptyCell}</span>
{/snippet}
{#snippet isDefault(withholding: Withholding)}{t(withholding.isDefault ? 'yes.' : 'no.')}{/snippet}
{#snippet status(withholding: Withholding)}
	{#if withholding.active}
		<span class="badge success">{t('withholdings.active')}</span>
	{:else}
		<span class="badge">{t('withholdings.inactive')}</span>
	{/if}
{/snippet}
{#snippet usedIn(withholding: Withholding)}<span class="muted">{t('withholdings.usage', { count: store.withholdingUsage.get(withholding.id ?? 0) ?? 0 })}</span>{/snippet}
{#snippet rowActions(withholding: Withholding)}
	{#if store.canWrite}
		{@const usage = store.withholdingUsage.get(withholding.id ?? 0) ?? 0}
		{@const toggleTip = t(withholding.active ? 'withholdings.deactivate_tip' : 'withholdings.activate_tip')}
		<div class="row actions">
			<button type="button" class="btn btn-icon" title={t('withholdings.edit')} aria-label={t('withholdings.edit')} onclick={() => store.openWithholdingForm(withholding)}><Icon name="edit" /></button>
			<button
				type="button"
				class="btn"
				title={toggleTip}
				disabled={store.isPending(pendingKey.action('withholding-toggle', withholding.id ?? 0))}
				aria-busy={store.isPending(pendingKey.action('withholding-toggle', withholding.id ?? 0))}
				onclick={() => toggle(withholding)}
			>{#if withholding.active}<Icon name="pause" /> {t('action.deactivate')}{:else}<Icon name="play" /> {t('action.activate')}{/if}</button>
			<button type="button" class="btn btn-icon danger apart" title={t('withholdings.delete')} aria-label={t('withholdings.delete')} onclick={() => askDelete(withholding, usage)}><Icon name="delete" /></button>
		</div>
	{/if}
{/snippet}

<div class="page">
	<PageHeader title={t('nav.withholdings')} subtitle={t('withholdings.subtitle')}>
		{#snippet actions()}
			{#if store.canWrite}
				<button type="button" class="btn btn-primary" onclick={() => store.openWithholdingForm(null)}><Icon name="add" /> {t('withholdings.new')}</button>
			{/if}
		{/snippet}
	</PageHeader>

	<section class="card">
		<p class="muted">{t('withholdings.explanation')}</p>
	</section>

	<section class="card">
		<div class="row">
			<h2 class="section-title">{t('withholdings.catalog')}</h2>
			{#if store.dataLoaded}<span class="badge accent">{store.withholdings.length}</span>{/if}
		</div>
		{#if store.dataStatus === 'error'}
			<ErrorState onretry={() => store.retryLoad()} />
		{:else if !store.dataLoaded}
			<Skeleton rows={3} height="2.4em" />
		{:else if store.withholdings.length === 0}
			<EmptyState
				icon="percent"
				title={t('withholdings.empty_title')}
				message={t(store.canWrite ? 'withholdings.empty_message' : 'withholdings.empty_read_only')}
			/>
		{:else}
			<DataList rows={store.withholdings} key={(withholding) => withholding.id ?? 0} {columns} actions={store.canWrite ? rowActions : undefined} />
		{/if}
	</section>
</div>

<style>
	p {
		margin: 0;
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
