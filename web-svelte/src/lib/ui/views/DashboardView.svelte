<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { goto } from '$app/navigation';
	import { onMount } from 'svelte';
	import { displayDate, isoDate, type Invoice } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app, pendingKey } from '../app.svelte';
		import { paths } from '../paths';
	import DataList, { type Column } from '../components/DataList.svelte';
	import InvoiceTotalCell from './invoice/InvoiceTotalCell.svelte';
	import EmptyState from '../components/EmptyState.svelte';
	import ErrorState from '../components/ErrorState.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import Skeleton from '../components/Skeleton.svelte';
	import DirectionCard from './dashboard/DirectionCard.svelte';
	import HeroCard from './dashboard/HeroCard.svelte';
	import { dashboardPeriod, monthKey, watchToday, barHeightCss, compactAmount, type RecentFilter } from './parts/dashboard';

	const CHART_MONTHS = 6;
	const SHORT_MONTH_CHARS = 3;
	const LINE_SEPARATOR = '\n';
	/** Shown instead of an amount while the account data could not be loaded (a 0 would read as real data). */
	const UNKNOWN = '—';

	const store = app();
	// «Today», its month and the chart months follow the clock: re-read when the tab shows again and when the day changes.
	let today = $state(new Date());
	const period = $derived(dashboardPeriod(today, CHART_MONTHS));
	// The summary may be from before midnight, or in another currency: opening the dashboard reads it again once if so.
	onMount(() => void store.refreshSummaryIfStale());
	onMount(() =>
		watchToday(
			{
				now: () => new Date(),
				setTimer: (fn, ms) => setTimeout(fn, ms),
				clearTimer: (handle) => clearTimeout(handle as ReturnType<typeof setTimeout>),
				onVisible: (fn) => {
					const listener = () => document.visibilityState === 'visible' && fn();
					document.addEventListener('visibilitychange', listener);
					return () => document.removeEventListener('visibilitychange', listener);
				}
			},
			(now) => {
				today = now;
				// The server computes the month and the window from the date the browser sends.
				void store.refreshSummaryIfStale();
			}
		)
	);

	const failed = $derived(store.dataStatus === 'error');
	const loading = $derived(!store.dataLoaded && !failed);
	const amount = (value: string) => (failed ? UNKNOWN : value);
	const code = $derived(store.settings.currencyCode);
	// Every figure is the server's (see `InvoiceSummary`); before the first answer the cards show a skeleton and the chart is flat.
	const summary = $derived(store.summary);
	const ZERO = { converted: 0, others: [] };
	const receivable = $derived(summary?.issued ?? { count: 0, monthCount: 0, month: ZERO, total: ZERO, pending: ZERO, monthly: [], recent: [] });
	const payable = $derived(summary?.received ?? { count: 0, monthCount: 0, month: ZERO, total: ZERO, pending: ZERO, monthly: [], recent: [] });
	const net = $derived(summary?.netBalance ?? 0);
	const months = $derived(
		(summary?.issued.monthly.length ? summary.issued.monthly : period.months).map((month) => ({ year: month.year, month: month.month, key: `${month.year}-${month.month}` }))
	);
	const receivableSeries = $derived(months.map((_, index) => receivable.monthly[index]?.total ?? 0));
	const payableSeries = $derived(months.map((_, index) => payable.monthly[index]?.total ?? 0));
	const chartMax = $derived(Math.max(0, ...receivableSeries, ...payableSeries));
	const caption = $derived(t(summary?.partlyConverted ? 'dashboard.amounts_partial' : 'dashboard.amounts_in', { code }));
	let recentFilter = $state<RecentFilter>('all');
	const recent = $derived(recentFilter === 'issued' ? receivable.recent : recentFilter === 'received' ? payable.recent : (summary?.recent ?? []));
	const recentFilters: { id: RecentFilter; label: string }[] = $derived([
		{ id: 'all', label: t('dashboard.filter_all') },
		{ id: 'issued', label: t('dashboard.filter_issued') },
		{ id: 'received', label: t('dashboard.filter_received') }
	]);
	const seeAllPath = $derived(recentFilter === 'received' ? paths.payables : paths.invoices);

	const recentColumns: Column<Invoice>[] = $derived([
		{ id: 'date', label: t('col.date'), cell: dateCell, cardSlot: 'meta' },
		{ id: 'number', label: t('col.number'), cell: numberCell, primary: true, cardSlot: 'title' },
		{ id: 'client', label: `${t('col.client')} / ${t('counterparty.supplier')}`, cell: clientCell, cardSlot: 'subtitle' },
		{ id: 'total', label: t('col.total'), cell: totalCell, align: 'end', cardSlot: 'amount' }
	]);

	function exportAll() {
		void store.exportAllInvoices('issued', t('file.export_all'));
	}

	function exportAllReceived() {
		void store.exportAllInvoices('received', t('file.export_received'));
	}

	const clientOf = (invoice: Invoice) => store.clientLabel(invoice.clientId, invoice.direction);
</script>

{#snippet dateCell(invoice: Invoice)}<span class="muted">{displayDate(invoice.date)}</span>{/snippet}
{#snippet numberCell(invoice: Invoice)}
	<span class="dir {invoice.direction}" aria-hidden="true"></span>
	<span class="dir-label {invoice.direction}">{t(invoice.direction === 'received' ? 'dashboard.kind_received' : 'dashboard.kind_issued')}</span>
	<button type="button" class="btn-link strong" title={t('action.view_detail')} onclick={() => invoice.id !== null && store.openDetail(invoice.id)}>{invoice.invoiceNumber}</button>
{/snippet}
{#snippet clientCell(invoice: Invoice)}<span class="client" title={clientOf(invoice)}>{clientOf(invoice)}</span>{/snippet}
{#snippet totalCell(invoice: Invoice)}<InvoiceTotalCell {invoice} />{/snippet}

<div class="page">
	<PageHeader title={t('nav.home')} subtitle={`${t('dashboard.subtitle', { date: displayDate(isoDate(today)) })} · ${t('dashboard.amounts_in', { code })}`}>
		{#snippet actions()}
			{#if store.canWrite}
				<span class="create-actions">
					<button type="button" class="btn btn-primary create-receivable" onclick={() => store.newInvoice()}>{t('action.create_invoice')}</button>
					<button type="button" class="btn" onclick={() => store.newInvoice('received')}>{t('nav.record_invoice')}</button>
				</span>
			{/if}
		{/snippet}
	</PageHeader>

	{#if failed}
		<ErrorState onretry={() => store.retryLoad()} />
	{/if}

	<div class="kpis">
		<div class="kpi-hero">
			<HeroCard
				{loading}
				label={t('dashboard.net_balance')}
				value={amount(store.money(net))}
				note={t('dashboard.net_hint')}
				tone={net < 0 ? 'danger' : 'success'}
				receivableLabel={t('dashboard.hero_receivable')}
				receivableValue={amount(store.money(receivable.pending.converted))}
				payableLabel={t('dashboard.hero_payable')}
				payableValue={amount(store.money(payable.pending.converted))}
			/>
		</div>
		<DirectionCard
			{loading}
			testid="kpi-receivable"
			title={t('dashboard.receivable_title')}
			tone="accent"
			monthLabel={t('dashboard.month_billed')}
			monthValue={amount(store.money(receivable.month.converted))}
			monthNote={failed ? null : store.othersText(receivable.month, LINE_SEPARATOR)}
			totalLine={`${t('dashboard.total_billed')}: ${amount(store.money(receivable.total.converted))}`}
			countLine={`${t('dashboard.month_count')}: ${failed ? UNKNOWN : receivable.monthCount}`}
		>
			{#snippet footer()}
				<a class="btn-link" href={paths.clients}>{t('nav.clients')} ({failed ? UNKNOWN : store.clients.length})</a>
			{/snippet}
		</DirectionCard>
		<DirectionCard
			{loading}
			testid="kpi-payable"
			title={t('dashboard.payable_title')}
			tone="danger"
			monthLabel={t('dashboard.month_paid_out')}
			monthValue={amount(store.money(payable.month.converted))}
			monthNote={failed ? null : store.othersText(payable.month, LINE_SEPARATOR)}
			totalLine={`${t('dashboard.total_received')}: ${amount(store.money(payable.total.converted))}`}
			countLine={`${t('dashboard.month_count_payable')}: ${failed ? UNKNOWN : payable.monthCount}`}
		/>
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
				{#each months as month, index (month.key)}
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
				<button type="button" class="btn-link" data-testid="recent-see-all" onclick={() => goto(seeAllPath)}>{t('dashboard.see_all_notes')}</button>
			</div>
			<div class="filters" role="group" aria-label={t('dashboard.filter_label')}>
				{#each recentFilters as option (option.id)}
					<button type="button" class="filter" aria-pressed={recentFilter === option.id} onclick={() => (recentFilter = option.id)}>{option.label}</button>
				{/each}
			</div>
			{#if loading}
				<Skeleton rows={4} height="2.4em" />
			{:else if failed}
				<p class="muted">{UNKNOWN}</p>
			{:else if recent.length === 0}
				<EmptyState icon="document" title={t('invoices.empty_title')} message={t('invoices.empty_message')} />
			{:else}
				<div class="recent">
					<DataList rows={recent} key={(invoice) => `${invoice.direction}-${invoice.id}`} columns={recentColumns} onCardClick={(invoice) => invoice.id !== null && store.openDetail(invoice.id)} />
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
			<button
				type="button"
				class="btn"
				disabled={receivable.count === 0 || store.isPending(pendingKey.exportCsv('issued'))}
				aria-busy={store.isPending(pendingKey.exportCsv('issued'))}
				onclick={exportAll}
			><Icon name="download" /> {t('dashboard.export_all')}</button>
			<button
				type="button"
				class="btn"
				disabled={payable.count === 0 || store.isPending(pendingKey.exportCsv('received'))}
				aria-busy={store.isPending(pendingKey.exportCsv('received'))}
				onclick={exportAllReceived}
			>
				<Icon name="download" /> {t('dashboard.export_all_payables')}
			</button>
		</div>
	</section>
</div>

<style>
	p {
		margin: 0;
	}

	.kpis {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		gap: var(--space-md);
	}

	@media (min-width: 640px) {
		.kpis {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}

		.kpi-hero {
			grid-column: 1 / -1;
		}
	}

	@media (min-width: 980px) {
		.kpis {
			grid-template-columns: minmax(0, 1.3fr) repeat(2, minmax(0, 1fr));
		}

		.kpi-hero {
			grid-column: auto;
		}
	}

	.create-actions {
		display: contents;
	}

	/* On phones the bottom nav already offers "Nueva" with both notes (only to users who can write, like these buttons). */
	@media (max-width: 639px) {
		.create-actions {
			display: none;
		}
	}

	.panels {
		display: grid;
		align-items: start;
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
		font-size: 12px;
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

	.filters {
		display: inline-flex;
		align-self: flex-start;
		margin: var(--space-sm) 0;
		gap: 2px;
		padding: 2px;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface-alt);
	}

	.filter {
		min-height: 28px;
		padding: 0 12px;
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--font-sm);
		cursor: pointer;
	}

	.filter[aria-pressed='true'] {
		background: var(--accent-soft);
		color: var(--text);
		font-weight: 600;
	}

	@media (pointer: coarse) {
		.filter {
			min-height: 44px;
		}
	}

	/* Direction marker next to the number: accent for collections, warning for payments. */
	.dir {
		display: inline-block;
		width: 8px;
		height: 8px;
		margin-right: 6px;
		border-radius: 50%;
		background: var(--accent);
		vertical-align: middle;
	}

	.dir.received {
		background: var(--warning);
	}

	.dir-label {
		margin-right: 6px;
		font-size: var(--font-sm);
		font-weight: 600;
		color: var(--text-muted);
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

	.recent :global(.table th:nth-child(3)),
	.recent :global(.table td:nth-child(3)) {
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
