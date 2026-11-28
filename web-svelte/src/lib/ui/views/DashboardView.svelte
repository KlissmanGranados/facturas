<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { goto } from '$app/navigation';
	import { displayDate, isoDate, total, type Invoice } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { directionLabel } from '../labels';
	import { paths } from '../paths';
	import DataList, { type Column } from '../components/DataList.svelte';
	import EmptyState from '../components/EmptyState.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import Skeleton from '../components/Skeleton.svelte';
	import StatCard from '../components/StatCard.svelte';
	import {
		amountsCaptionKey,
		lastMonths,
		monthKey,
		monthlyTotals,
		monthPrefix,
		netBalance,
		summarizeDirection,
		barHeightCss,
		compactAmount
	} from './parts/dashboard';

	const CHART_MONTHS = 6;
	const RECENT_COUNT = 6;
	const SHORT_MONTH_CHARS = 3;
	const LINE_SEPARATOR = '\n';

	const store = app();
	const today = new Date();
	const prefix = monthPrefix(today);

	const loading = $derived(!store.dataLoaded);
	const code = $derived(store.settings.currencyCode);
	const receivable = $derived(summarizeDirection(store.invoices, prefix, code));
	const payable = $derived(summarizeDirection(store.receivedInvoices, prefix, code));
	const net = $derived(netBalance(receivable.total, payable.total));
	const months = lastMonths(today, CHART_MONTHS);
	const receivableSeries = $derived(monthlyTotals(store.invoices, months, code));
	const payableSeries = $derived(monthlyTotals(store.receivedInvoices, months, code));
	const chartMax = $derived(Math.max(0, ...receivableSeries, ...payableSeries));
	const caption = $derived(t(amountsCaptionKey([...store.invoices, ...store.receivedInvoices], code), { code }));
	const recent = $derived(
		[...store.invoices, ...store.receivedInvoices]
			.sort((a, b) => b.date.localeCompare(a.date) || (b.id ?? 0) - (a.id ?? 0))
			.slice(0, RECENT_COUNT)
	);

	const recentColumns: Column<Invoice>[] = $derived([
		{ id: 'date', label: t('col.date'), cell: dateCell, cardSlot: 'meta' },
		{ id: 'direction', label: t('col.direction'), cell: directionCell, cardSlot: 'badge' },
		{ id: 'number', label: t('col.number'), cell: numberCell, primary: true, cardSlot: 'title' },
		{ id: 'client', label: `${t('col.client')} / ${t('counterparty.supplier')}`, cell: clientCell, cardSlot: 'subtitle' },
		{ id: 'total', label: t('col.total'), cell: totalCell, align: 'end', cardSlot: 'amount' }
	]);

	function exportAll() {
		store.exportCsv($state.snapshot(store.invoices), t('file.export_all'));
	}

	function exportAllReceived() {
		store.exportCsv($state.snapshot(store.receivedInvoices), t('file.export_received'), 'received');
	}

	const clientOf = (invoice: Invoice) => store.clientLabel(invoice.clientId, invoice.direction);
</script>

{#snippet dateCell(invoice: Invoice)}<span class="muted">{displayDate(invoice.date)}</span>{/snippet}
{#snippet directionCell(invoice: Invoice)}<span class="badge {invoice.direction === 'received' ? 'warning' : 'accent'}">{directionLabel(invoice.direction)}</span>{/snippet}
{#snippet numberCell(invoice: Invoice)}
	<button type="button" class="btn-link strong" title={t('action.view_detail')} onclick={() => invoice.id !== null && store.openDetail(invoice.id)}>{invoice.invoiceNumber}</button>
{/snippet}
{#snippet clientCell(invoice: Invoice)}<span class="client" title={clientOf(invoice)}>{clientOf(invoice)}</span>{/snippet}
{#snippet totalCell(invoice: Invoice)}<span class="strong">{store.invoiceMoney(invoice, total(invoice))}</span>{/snippet}

<div class="page">
	<PageHeader title={t('nav.home')} subtitle={t('dashboard.subtitle', { date: displayDate(isoDate(today)) })}>
		{#snippet actions()}
			{#if store.canWrite}
				<button type="button" class="btn btn-primary" onclick={() => store.newInvoice()}>{t('action.create_invoice')}</button>
				<button type="button" class="btn" onclick={() => store.newInvoice('received')}>{t('nav.record_invoice')}</button>
			{/if}
		{/snippet}
	</PageHeader>

	<h2 class="section-title">{t('dashboard.receivable_title')} <span class="muted section-currency">· {t('dashboard.amounts_in', { code })}</span></h2>
	<div class="stats">
		<StatCard
			{loading}
			icon="money"
			label={t('dashboard.month_billed')}
			value={store.money(receivable.month.converted)}
			note={store.othersText(receivable.month, LINE_SEPARATOR)}
		/>
		<StatCard {loading} icon="document" label={t('dashboard.month_count')} value={String(receivable.monthCount)} tone="success" />
		<StatCard
			{loading}
			icon="chart"
			label={t('dashboard.total_billed')}
			value={store.money(receivable.total.converted)}
			note={store.othersText(receivable.total, LINE_SEPARATOR)}
			tone="warning"
		/>
		<StatCard
			{loading}
			icon="money"
			label={t('dashboard.pending_receivable')}
			value={store.money(receivable.pending.converted)}
			note={store.othersText(receivable.pending, LINE_SEPARATOR)}
		/>
	</div>

	<h2 class="section-title">{t('dashboard.payable_title')} <span class="muted section-currency">· {t('dashboard.amounts_in', { code })}</span></h2>
	<div class="stats">
		<StatCard
			{loading}
			icon="money"
			label={t('dashboard.month_paid_out')}
			value={store.money(payable.month.converted)}
			note={store.othersText(payable.month, LINE_SEPARATOR)}
			tone="danger"
		/>
		<StatCard {loading} icon="document" label={t('dashboard.month_count_payable')} value={String(payable.monthCount)} tone="success" />
		<StatCard
			{loading}
			icon="chart"
			label={t('dashboard.total_received')}
			value={store.money(payable.total.converted)}
			note={store.othersText(payable.total, LINE_SEPARATOR)}
			tone="warning"
		/>
		<StatCard
			{loading}
			icon="money"
			label={t('dashboard.pending_payable')}
			value={store.money(payable.pending.converted)}
			note={store.othersText(payable.pending, LINE_SEPARATOR)}
			tone="danger"
		/>
	</div>

	<div class="stats">
		<StatCard
			{loading}
			icon="chart"
			label={t('dashboard.net_balance')}
			value={store.money(net)}
			note={t('dashboard.net_hint')}
			tone={net < 0 ? 'danger' : 'success'}
		/>
		<StatCard {loading} icon="people" label={t('nav.clients')} value={String(store.clients.length)} />
	</div>

	<div class="panels">
		<section class="card">
			<h2 class="section-title">{t('dashboard.chart_title_both')}</h2>
			<p class="caption muted">{caption}</p>
			<div class="legend">
				<span class="key receivable">{t('dashboard.receivable_title')}</span>
				<span class="key payable">{t('dashboard.payable_title')}</span>
			</div>
			<div class="chart" role="group" aria-label={t('dashboard.chart_title_both')}>
				{#each months as month, index (month.prefix)}
					{@const label = [...t(monthKey(month.month))].slice(0, SHORT_MONTH_CHARS).join('')}
					<div class="slot">
						<div class="plot">
							{#each [{ kind: 'receivable', value: receivableSeries[index], name: t('dashboard.receivable_title') }, { kind: 'payable', value: payableSeries[index], name: t('dashboard.payable_title') }] as bar (bar.kind)}
								{@const full = `${bar.name} ${t(monthKey(month.month))}: ${store.money(bar.value)}`}
								<div
									class="bar {bar.kind}"
									role="img"
									data-testid="chart-bar"
									data-zero={bar.value === 0}
									aria-label={full}
									title={full}
									style:height={barHeightCss(bar.value, chartMax)}
								>
									{#if bar.value !== 0}<span class="value" aria-hidden="true">{compactAmount(bar.value, store.locale)}</span>{/if}
								</div>
							{/each}
						</div>
						<span class="month muted">{label}</span>
					</div>
				{/each}
			</div>
		</section>

		<section class="card">
			<div class="row">
				<h2 class="section-title">{t('dashboard.recent_both')}</h2>
				<span class="spacer"></span>
				<button type="button" class="btn-link" onclick={() => goto(paths.invoices)}>{t('dashboard.see_all')}</button>
				<button type="button" class="btn-link" onclick={() => goto(paths.payables)}>{t('dashboard.see_all_payables')}</button>
			</div>
			{#if loading}
				<Skeleton rows={4} height="2.4em" />
			{:else if recent.length === 0}
				<EmptyState icon="document" title={t('invoices.empty_title')} message={t('invoices.empty_message')} />
			{:else}
				<div class="recent">
					<DataList rows={recent} key={(invoice) => `${invoice.direction}-${invoice.id}`} columns={recentColumns} />
				</div>
			{/if}
		</section>
	</div>

	<section class="card export">
		<div>
			<h2 class="section-title">{t('dashboard.export_title')}</h2>
			<p class="muted">{t('dashboard.export_hint')}</p>
		</div>
		<div class="row">
			<button type="button" class="btn" disabled={store.invoices.length === 0} onclick={exportAll}><Icon name="download" /> {t('dashboard.export_all')}</button>
			<button type="button" class="btn" disabled={store.receivedInvoices.length === 0} onclick={exportAllReceived}>
				<Icon name="download" /> {t('dashboard.export_all_payables')}
			</button>
		</div>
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
		height: 240px;
		padding-top: 20px;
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

	.plot {
		gap: 3px;
	}

	.legend {
		display: flex;
		gap: var(--space-md);
		font-size: 12.5px;
	}

	.key::before {
		content: '';
		display: inline-block;
		width: 10px;
		height: 10px;
		margin-right: 6px;
		border-radius: 2px;
		background: var(--accent);
	}

	.key.payable::before {
		background: var(--warning);
	}

	.bar {
		position: relative;
		width: 28%;
		max-width: 28px;
		border-radius: 6px 6px 0 0;
		background: var(--accent);
		opacity: 0.85;
	}

	.bar.payable {
		background: var(--warning);
	}

	.value {
		position: absolute;
		bottom: calc(100% + 4px);
		left: 50%;
		transform: translateX(-50%);
		font-size: 11px;
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
		color: var(--text);
	}

	.month {
		height: 22px;
		line-height: 22px;
		font-size: 12px;
	}

	.strong {
		font-weight: 600;
	}

	.client {
		display: block;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	/* The half-width card must never scroll sideways: the client column absorbs the slack and ellipsizes. */
	.recent :global(.table th),
	.recent :global(.table td) {
		padding-inline: 6px;
		white-space: nowrap;
	}

	.recent :global(.table th:nth-child(4)),
	.recent :global(.table td:nth-child(4)) {
		width: 100%;
		max-width: 0;
	}

	.recent :global(.table td:last-child),
	.recent :global(.table th:last-child) {
		text-align: right;
	}

	.recent :global(.badge) {
		padding-inline: 8px;
	}

	.export {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-md);
		flex-wrap: wrap;
	}
</style>
