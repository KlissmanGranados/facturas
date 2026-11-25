<script lang="ts">
	import { money, percent, type Withholding } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';
	import EmptyState from '../components/EmptyState.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import { deleteWithholdingMessage } from './parts/forms';

	const store = app();

	async function toggle(withholding: Withholding) {
		const account = store.account;
		if (!account) return;
		const updated: Withholding = { ...$state.snapshot(withholding), active: !withholding.active };
		const saved = await store.take(store.withholdingService.save(account, updated));
		if (!saved) return;
		store.toastOk(t(updated.active ? 'toast.withholding_activated' : 'toast.withholding_deactivated', { name: saved.name }));
		await store.reload();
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
				const done = await store.take(store.withholdingService.delete(account, id).then(() => true));
				if (!done) return;
				store.toastOk(t('toast.withholding_deleted'));
				await store.reload();
			}
		});
	}
</script>

<div class="page">
	<PageHeader title={t('nav.withholdings')} subtitle={t('withholdings.subtitle')}>
		{#snippet actions()}
			{#if store.canWrite}
				<button type="button" class="btn btn-primary" onclick={() => store.openWithholdingForm(null)}>{icons.add} {t('withholdings.new')}</button>
			{/if}
		{/snippet}
	</PageHeader>

	<section class="card">
		<p class="muted">{t('withholdings.explanation')}</p>
	</section>

	<section class="card">
		<div class="row">
			<h2 class="section-title">{t('withholdings.catalog')}</h2>
			<span class="badge accent">{store.withholdings.length}</span>
		</div>
		{#if store.withholdings.length === 0}
			<EmptyState
				icon={icons.percent}
				title={t('withholdings.empty_title')}
				message={t(store.canWrite ? 'withholdings.empty_message' : 'withholdings.empty_read_only')}
			/>
		{:else}
			<div class="table-wrap">
				<table class="table">
					<thead>
						<tr>
							<th>{t('withholdings.col_withholding')}</th>
							<th>{t('withholdings.col_rate')}</th>
							<th>{t('withholdings.col_base')}</th>
							<th>{t('withholdings.col_subtrahend')}</th>
							<th>{t('withholdings.col_default')}</th>
							<th>{t('col.status')}</th>
							<th>{t('withholdings.col_used_in')}</th>
							<th>{t('col.actions')}</th>
						</tr>
					</thead>
					<tbody>
						{#each store.withholdings as withholding (withholding.id)}
							{@const usage = store.withholdingUsage.get(withholding.id ?? 0) ?? 0}
							<tr>
								<td class="strong">{withholding.name}</td>
								<td class="nowrap">{percent(withholding.rate)}</td>
								<td class="muted">{t(withholding.base === 'taxes' ? 'withholdings.base_taxes' : 'withholdings.base_subtotal')}</td>
								<td class="nowrap muted">{(withholding.subtrahend ?? 0) > 0 ? money(withholding.subtrahend ?? 0, withholding.subtrahendCurrencySymbol ?? withholding.subtrahendCurrencyCode ?? '') : icons.emptyCell}</td>
								<td>{withholding.isDefault ? t('yes.') : icons.emptyCell}</td>
								<td>
									{#if withholding.active}
										<span class="badge success">{t('withholdings.active')}</span>
									{:else}
										<span class="badge">{t('withholdings.inactive')}</span>
									{/if}
								</td>
								<td class="muted">{t('withholdings.usage', { count: usage })}</td>
								<td>
									{#if store.canWrite}
										{@const toggleTip = t(withholding.active ? 'withholdings.deactivate_tip' : 'withholdings.activate_tip')}
										<div class="row actions">
											<button
												type="button"
												class="btn btn-icon"
												title={t('withholdings.edit')}
												aria-label={t('withholdings.edit')}
												onclick={() => store.openWithholdingForm(withholding)}>{icons.edit}</button
											>
											<button type="button" class="btn btn-icon" title={toggleTip} aria-label={toggleTip} onclick={() => toggle(withholding)}
												>{withholding.active ? icons.pause : icons.next}</button
											>
											<button
												type="button"
												class="btn btn-icon danger"
												title={t('withholdings.delete')}
												aria-label={t('withholdings.delete')}
												onclick={() => askDelete(withholding, usage)}>{icons.delete}</button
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
