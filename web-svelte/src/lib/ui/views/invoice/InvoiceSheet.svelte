<script lang="ts">
	import {
		amount,
		amountDue,
		amountDueInRateCurrency,
		displayDate,
		itemSubtotal,
		money,
		needsExchangeRate,
		percent,
		rate,
		subtotal,
		taxAmount,
		taxesTotal,
		total,
		totalInRateCurrency,
		withholdingAmount,
		type AppSettings,
		type Client,
		type Invoice
	} from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { sheetParties, withholdingAgent, withholdingLabel } from './rules';

	interface Props {
		invoice: Invoice;
		client: Client | undefined;
		settings: AppSettings;
	}

	/** The printable invoice document: the detail view and the editor's live preview. */
	let { invoice, client, settings }: Props = $props();

	const cash = (value: number) => money(value, invoice.currencySymbol);
	const base = $derived(subtotal(invoice));
	const taxesBase = $derived(taxesTotal(invoice));
	const withheld = $derived(invoice.withholdings.length > 0);
	const received = $derived(invoice.direction === 'received');
	const nonFiscal = $derived(!received && !invoice.fiscal);
	const number = $derived(invoice.invoiceNumber.trim());
	const notes = $derived(invoice.notes.trim());
	const withRate = $derived(needsExchangeRate(invoice));
	const parties = $derived(sheetParties(invoice.direction, settings, client));
	const agent = $derived(withholdingAgent(invoice.direction, settings, client));
</script>

<article class="sheet">
	<div class="columns">
		<div>
			{#if received}<div class="caption">{t('sheet.supplier').toUpperCase()}</div>{/if}
			{#if parties.header.name}
				<div class="issuer">{parties.header.name}</div>
				{#each parties.header.lines as line, i (i)}<div class="muted-line">{line}</div>{/each}
			{:else if received}
				<em class="paper-muted">{t('sheet.select_supplier')}</em>
			{:else}
				<div class="issuer paper-muted">{t('sheet.issuer_missing')}</div>
				<div class="hint">{t('sheet.issuer_hint')}</div>
			{/if}
		</div>
		<div class="end">
			<div class="title">{received ? t('sheet.title_received') : t('sheet.title')}</div>
			{#if nonFiscal}
				<div class="non-fiscal" data-testid="sheet-non-fiscal">{t('sheet.non_fiscal')}</div>
			{/if}
			{#if number}
				<strong>{t('sheet.number', { number })}</strong>
			{:else}
				<em class="paper-muted">{t('sheet.no_number')}</em>
			{/if}
		</div>
	</div>

	<div class="columns">
		<div>
			<div class="caption">{(received ? t('sheet.billed_to') : t('sheet.bill_to')).toUpperCase()}</div>
			{#if parties.billTo.name}
				<strong>{parties.billTo.name}</strong>
				{#each parties.billTo.lines as line, i (i)}<div class="muted-line">{line}</div>{/each}
			{:else if received}
				<em class="paper-muted">{t('sheet.issuer_missing')}</em>
				<div class="hint">{t('sheet.issuer_hint')}</div>
			{:else}
				<em class="paper-muted">{t('sheet.select_client')}</em>
			{/if}
		</div>
		<div>
			<div class="caption">{t('sheet.details').toUpperCase()}</div>
			<dl>
				<dt>{t('sheet.issue_date')}</dt>
				<dd>{displayDate(invoice.date)}</dd>
				<dt>{t('sheet.currency')}</dt>
				<dd>{invoice.currencyCode}</dd>
				{#if withRate}
					<dt>{t('sheet.exchange_rate')}</dt>
					<dd>1 {invoice.rateCurrencyCode} = {rate(invoice.exchangeRate)} {invoice.currencyCode}</dd>
				{/if}
			</dl>
		</div>
	</div>

	<div class="items-scroll">
<table class="items">
		<thead>
			<tr>
				<th>{t('col.description').toUpperCase()}</th>
				<th class="num">{t('col.quantity').toUpperCase()}</th>
				<th class="num">{t('col.price').toUpperCase()}</th>
				<th class="num">{t('col.amount').toUpperCase()}</th>
			</tr>
		</thead>
		<tbody>
			{#each invoice.items as item, i (i)}
				<tr>
					<td class="description">{item.description}</td>
					<td class="num">{amount(item.quantity)}</td>
					<td class="num">{cash(item.unitPrice)}</td>
					<td class="num">{cash(itemSubtotal(item))}</td>
				</tr>
			{:else}
				<tr>
					<td colspan="4" class="no-items"><em class="paper-muted">{t('sheet.no_items')}</em></td>
				</tr>
			{/each}
		</tbody>
	</table>
</div>
	<div class="totals">
		<div class="total-row">
			<span class="paper-muted">{t('totals.subtotal')}</span>
			<span class="num">{cash(base)}</span>
		</div>
		{#each invoice.taxes as tax, i (i)}
			<div class="total-row">
				<span class="paper-muted">{tax.name} ({percent(tax.rate)})</span>
				<span class="num">{cash(taxAmount(tax, base))}</span>
			</div>
		{/each}
		<hr />
		{#if withheld}
			<div class="total-row">
				<strong>{t('totals.total', { code: invoice.currencyCode })}</strong>
				<strong class="num">{cash(total(invoice))}</strong>
			</div>
			{#if agent}
				<div class="total-row paper-muted">
					<span>{t(agent.document ? 'totals.withheld_by_doc' : 'totals.withheld_by', agent)}</span>
				</div>
			{/if}
			{#each invoice.withholdings as item, i (i)}
				<div class="total-row">
					<span class="paper-muted">{withholdingLabel(item, t, invoice)}</span>
					<span class="num">-{cash(withholdingAmount(item, base, taxesBase, invoice))}</span>
				</div>
			{/each}
			<div class="total-row grand">
				<strong>{t('totals.net_due', { code: invoice.currencyCode })}</strong>
				<strong class="num accent">{cash(amountDue(invoice))}</strong>
			</div>
		{:else}
			<div class="total-row grand">
				<strong>{t('totals.total', { code: invoice.currencyCode })}</strong>
				<strong class="num accent">{cash(total(invoice))}</strong>
			</div>
		{/if}
		{#if withRate && invoice.exchangeRate > 0}
			<div class="total-row paper-muted">
				<span>{t('sheet.equivalent_in', { code: invoice.rateCurrencyCode })}</span>
				<span class="num">{money(withheld ? amountDueInRateCurrency(invoice) : totalInRateCurrency(invoice), invoice.rateCurrencySymbol)}</span>
			</div>
		{/if}
	</div>

	{#if notes}
		<div class="notes">
			<div class="caption">{t('sheet.notes').toUpperCase()}</div>
			<p class="paper-muted">{notes}</p>
		</div>
	{/if}
</article>

<style>
	.sheet {
		box-sizing: border-box;
		width: 100%;
		max-width: 700px;
		margin: 0 auto;
		padding: 36px;
		background: var(--paper);
		color: var(--paper-text);
		border: 1px solid var(--paper-border);
		border-radius: 4px;
		box-shadow: var(--shadow);
		display: flex;
		flex-direction: column;
		gap: var(--space-lg);
		font-size: 14px;
	}

	.columns {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: var(--space-md);
	}

	.end {
		display: flex;
		flex-direction: column;
		align-items: flex-end;
		text-align: right;
	}

	.issuer {
		font-size: 16px;
		font-weight: 700;
	}

	.title {
		font-size: 24px;
		font-weight: 700;
		color: var(--paper-accent);
	}

	.non-fiscal {
		align-self: flex-end;
		padding: 1px 8px;
		border: 1.5px solid var(--paper-accent);
		border-radius: 4px;
		color: var(--paper-accent);
		font-size: 12px;
		font-weight: 700;
		letter-spacing: 0.08em;
	}

	.paper-muted,
	.muted-line,
	.hint {
		color: var(--paper-muted);
	}

	.muted-line {
		font-size: 12.5px;
		white-space: pre-line;
		overflow-wrap: anywhere;
	}

	.hint {
		font-size: 12px;
		font-style: italic;
	}

	.caption {
		font-size: 11px;
		font-weight: 700;
		color: var(--paper-muted);
		margin-bottom: 2px;
	}

	dl {
		display: grid;
		grid-template-columns: minmax(80px, 110px) minmax(0, 1fr);
		margin: 0;
		font-size: 12.5px;
		row-gap: 2px;
	}

	dt {
		color: var(--paper-muted);
	}

	dd {
		margin: 0;
		font-weight: 700;
	}

	.items-scroll {
		overflow-x: auto;
		margin-bottom: calc(var(--space-md) - var(--space-lg));
	}

	.items {
		width: 100%;
		border-collapse: collapse;
	}

	.items th {
		background: var(--paper-soft);
		font-size: 11px;
		font-weight: 700;
		color: var(--paper-muted);
		text-align: left;
		padding: 6px 8px;
	}

	.items th.num {
		text-align: right;
	}

	.items td {
		padding: 8px;
		border-bottom: 1px solid var(--paper-border);
		vertical-align: top;
	}

	.description {
		overflow-wrap: break-word;
		word-break: normal;
		hyphens: auto;
		width: 100%;
		min-width: 90px;
	}

	.items td.num,
	.items th.num {
		white-space: nowrap;
	}

	.no-items {
		text-align: center;
		padding: var(--space-md) 8px;
	}

	.totals {
		align-self: flex-end;
		width: min(320px, 100%);
		display: flex;
		flex-direction: column;
		gap: 2px;
	}

	.total-row {
		display: flex;
		justify-content: space-between;
		gap: var(--space-sm);
	}

	.grand strong:first-child {
		font-size: 15px;
	}

	.accent {
		font-size: 18px;
		color: var(--paper-accent);
	}

	hr {
		width: 100%;
		border: 0;
		border-top: 1px solid var(--paper-border);
		margin: var(--space-sm) 0;
	}

	.notes p {
		margin: 0;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}

	@media (max-width: 639px) {
		.columns {
			grid-template-columns: minmax(0, 1fr);
		}

		.end {
			align-items: flex-start;
			text-align: left;
		}

		.items th,
		.items td {
			padding: 6px 4px;
			font-size: 12px;
		}

		.items th {
			font-size: 10.5px;
		}

		.items td.num {
			font-size: 11.5px;
		}
	}

	@media (max-width: 560px) {
		.sheet {
			padding: 20px;
		}
	}
</style>
