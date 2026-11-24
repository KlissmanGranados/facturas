<script lang="ts">
	import { newTax, percent, type Tax } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';
	import EmptyState from '../components/EmptyState.svelte';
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

<div class="page">
	<PageHeader title={t('nav.taxes')} subtitle={t('taxes.subtitle')}>
		{#snippet actions()}
			{#if store.canWrite}
				<button type="button" class="btn btn-primary" onclick={() => store.openTaxForm(null)}>{icons.add} {t('taxes.new')}</button>
			{/if}
		{/snippet}
	</PageHeader>

	<section class="card">
		<p class="muted">{t('taxes.explanation')}</p>
	</section>

	<section class="card">
		<div class="row">
			<h2 class="section-title">{t('taxes.catalog')}</h2>
			<span class="badge accent">{store.taxes.length}</span>
		</div>
		{#if store.taxes.length === 0}
			<EmptyState
				icon={icons.percent}
				title={t('taxes.empty_title')}
				message={t(store.canWrite ? 'taxes.empty_message' : 'taxes.empty_read_only')}
			/>
			{#if store.canWrite}
				<div class="quick">
					<button type="button" class="btn" onclick={quickCreate}>{icons.add} {t('taxes.quick_create')}</button>
				</div>
			{/if}
		{:else}
			<div class="table-wrap">
				<table class="table">
					<thead>
						<tr>
							<th>{t('taxes.col_tax')}</th>
							<th>{t('taxes.col_rate')}</th>
							<th>{t('taxes.col_default')}</th>
							<th>{t('col.status')}</th>
							<th>{t('taxes.col_used_in')}</th>
							<th>{t('col.actions')}</th>
						</tr>
					</thead>
					<tbody>
						{#each store.taxes as tax (tax.id)}
							{@const usage = store.taxUsage.get(tax.id ?? 0) ?? 0}
							<tr>
								<td class="strong">{tax.name}</td>
								<td class="nowrap">{percent(tax.rate)}</td>
								<td>{tax.isDefault ? t('yes.') : icons.emptyCell}</td>
								<td>
									{#if tax.active}
										<span class="badge success">{t('taxes.active')}</span>
									{:else}
										<span class="badge">{t('taxes.inactive')}</span>
									{/if}
								</td>
								<td class="muted">{t('taxes.usage', { count: usage })}</td>
								<td>
									{#if store.canWrite}
										{@const toggleTip = t(tax.active ? 'taxes.deactivate_tip' : 'taxes.activate_tip')}
										<div class="row actions">
											<button
												type="button"
												class="btn btn-icon"
												title={t('taxes.edit')}
												aria-label={t('taxes.edit')}
												onclick={() => store.openTaxForm(tax)}>{icons.edit}</button
											>
											<button type="button" class="btn btn-icon" title={toggleTip} aria-label={toggleTip} onclick={() => toggle(tax)}
												>{tax.active ? icons.pause : icons.next}</button
											>
											<button
												type="button"
												class="btn btn-icon danger"
												title={t('taxes.delete')}
												aria-label={t('taxes.delete')}
												onclick={() => askDelete(tax, usage)}>{icons.delete}</button
											>
										</div>
									{:else}
										{icons.emptyCell}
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
		margin: 0;
	}

	.quick {
		display: flex;
		justify-content: center;
	}

	.strong {
		font-weight: 600;
	}

	.nowrap {
		white-space: nowrap;
	}

	.actions {
		gap: 4px;
		flex-wrap: nowrap;
	}
</style>
