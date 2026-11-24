<script lang="ts">
	import { goto } from '$app/navigation';
	import { displayDate, isoDate, total } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';
	import { paths } from '../paths';
	import EmptyState from '../components/EmptyState.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import StatCard from '../components/StatCard.svelte';
	import { amountsCaptionKey, inMonth, lastMonths, monthKey, monthlyTotals, monthPrefix } from './parts/dashboard';

	const CHART_MONTHS = 6;
	const RECENT_COUNT = 6;
	const SHORT_MONTH_CHARS = 3;
	const LINE_SEPARATOR = '\n';

	const store = app();
	const today = new Date();

	const monthInvoices = $derived(inMonth(store.invoices, monthPrefix(today)));
	const monthTotals = $derived(store.displayTotals(monthInvoices));
	const grandTotals = $derived(store.displayTotals(store.invoices));
	const months = lastMonths(today, CHART_MONTHS);
	const chartTotals = $derived(monthlyTotals(store.invoices, months, store.settings.currencyCode));
	const chartMax = $derived(Math.max(0, ...chartTotals));
	const caption = $derived(t(amountsCaptionKey(store.invoices, store.settings.currencyCode), { code: store.settings.currencyCode }));
	const recent = $derived(store.invoices.slice(0, RECENT_COUNT));

	let hovered = $state<number | null>(null);

	/** Bar height in percent of the plot; empty months keep a thin line. */
	function barHeight(value: number): string {
		const ratio = chartMax > 0 ? value / chartMax : 0;
		const min = value > 0 ? 4 : 2;
		return `max(${ratio * 100}%, ${min}px)`;
	}

	function exportAll() {
		store.exportCsv($state.snapshot(store.invoices), t('file.export_all'));
	}
</script>

<div class="page">
	<PageHeader title={t('nav.home')} subtitle={t('dashboard.subtitle', { date: displayDate(isoDate(today)) })}>
		{#snippet actions()}
			{#if store.canWrite}
				<button type="button" class="btn btn-primary" onclick={() => store.newInvoice()}>{t('action.create_invoice')}</button>
			{/if}
		{/snippet}
	</PageHeader>

	<div class="stats">
		<StatCard
			icon={icons.money}
			label={t('dashboard.month_billed')}
			value={store.money(monthTotals.converted)}
			note={store.othersText(monthTotals, LINE_SEPARATOR)}
		/>
		<StatCard icon={icons.document} label={t('dashboard.month_count')} value={String(monthInvoices.length)} tone="success" />
		<StatCard
			icon={icons.chart}
			label={t('dashboard.total_billed')}
			value={store.money(grandTotals.converted)}
			note={store.othersText(grandTotals, LINE_SEPARATOR)}
			tone="warning"
		/>
		<StatCard icon={icons.people} label={t('nav.clients')} value={String(store.clients.length)} />
	</div>

	<div class="panels">
		<section class="card">
			<h2 class="section-title">{t('dashboard.chart_title')}</h2>
			<p class="caption muted">{caption}</p>
			<div class="chart" role="img" aria-label={t('dashboard.chart_title')} onmouseleave={() => (hovered = null)}>
				{#each months as month, index (month.prefix)}
					{@const value = chartTotals[index]}
					{@const current = index === months.length - 1}
					{@const showValue = hovered === index || (current && hovered === null)}
					<div class="slot" role="presentation" onmouseenter={() => (hovered = index)}>
						<div class="plot">
							<div class="bar" class:strong={current || hovered === index} style:height={barHeight(value)}>
								{#if showValue}<span class="value">{store.money(value)}</span>{/if}
							</div>
						</div>
						<span class="month muted">{[...t(monthKey(month.month))].slice(0, SHORT_MONTH_CHARS).join('')}</span>
					</div>
				{/each}
			</div>
		</section>

		<section class="card">
			<div class="row">
				<h2 class="section-title">{t('dashboard.recent')}</h2>
				<span class="spacer"></span>
				<button type="button" class="link" onclick={() => goto(paths.invoices)}>{t('dashboard.see_all')}</button>
			</div>
			{#if store.invoices.length === 0}
				<EmptyState icon={icons.document} title={t('invoices.empty_title')} message={t('invoices.empty_message')} />
			{:else}
				<div class="table-wrap">
					<table class="table">
						<thead>
							<tr>
								<th>{t('col.date')}</th>
								<th>{t('col.number')}</th>
								<th>{t('col.client')}</th>
								<th class="num">{t('col.total')}</th>
							</tr>
						</thead>
						<tbody>
							{#each recent as invoice (invoice.id)}
								<tr>
									<td class="muted">{displayDate(invoice.date)}</td>
									<td>
										<button
											type="button"
											class="link strong"
											title={t('action.view_detail')}
											onclick={() => invoice.id !== null && store.openDetail(invoice.id)}>{invoice.invoiceNumber}</button
										>
									</td>
									<td class="client" title={store.clientLabel(invoice.clientId)}>{store.clientLabel(invoice.clientId)}</td>
									<td class="num strong">{store.invoiceMoney(invoice, total(invoice))}</td>
								</tr>
							{/each}
						</tbody>
					</table>
				</div>
			{/if}
		</section>
	</div>

	<section class="card export">
		<div>
			<h2 class="section-title">{t('dashboard.export_title')}</h2>
			<p class="muted">{t('dashboard.export_hint')}</p>
		</div>
		<button type="button" class="btn" disabled={store.invoices.length === 0} onclick={exportAll}>{icons.download} {t('dashboard.export_all')}</button>
	</section>
</div>

<style>
	p {
		margin: 0;
	}

	.stats {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: var(--space-md);
	}

	@media (min-width: 980px) {
		.stats {
			grid-template-columns: repeat(4, minmax(0, 1fr));
		}
	}

	.panels {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		gap: var(--space-md);
	}

	@media (min-width: 900px) {
		.panels {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}
	}

	.caption {
		font-size: 12.5px;
	}

	.chart {
		display: flex;
		height: 190px;
		padding-top: 18px;
	}

	.slot {
		flex: 1;
		display: flex;
		flex-direction: column;
		align-items: center;
		min-width: 0;
	}

	.plot {
		flex: 1;
		width: 100%;
		display: flex;
		align-items: flex-end;
		justify-content: center;
		border-bottom: 1px solid var(--border);
	}

	.bar {
		position: relative;
		width: 50%;
		max-width: 46px;
		border-radius: 6px 6px 0 0;
		background: var(--accent);
		opacity: 0.45;
	}

	.bar.strong {
		opacity: 1;
	}

	.value {
		position: absolute;
		bottom: calc(100% + 4px);
		left: 50%;
		transform: translateX(-50%);
		font-size: 12px;
		white-space: nowrap;
		color: var(--text);
	}

	.month {
		height: 22px;
		line-height: 22px;
		font-size: 12px;
	}

	.link {
		border: 0;
		padding: 0;
		background: none;
		font: inherit;
		color: var(--accent-hover);
		cursor: pointer;
	}

	.link:hover {
		text-decoration: underline;
	}

	.strong {
		font-weight: 600;
	}

	.client {
		max-width: 320px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.export {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-md);
		flex-wrap: wrap;
	}
</style>
