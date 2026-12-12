<script lang="ts">
	import {
		amount,
		amountDue,
		amountDueInRateCurrency,
		displayDate,
		itemSubtotal,
		deduction,
		money,
		needsExchangeRate,
		percent,
		rate,
		subtotal,
		taxAmount,
		taxesTotal,
		total,
		totalInRateCurrency,
		taxAmountsByKey,
		withholdingAmount,
		type AppSettings,
		type Client,
		type Invoice
	} from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { sheetParties, taxUnitFormula, withholdingAgent, withholdingLabel } from './rules';

	interface Props {
		invoice: Invoice;
		client: Client | undefined;
		settings: AppSettings;
	}

	/** The printable invoice document: the detail view and the editor's live preview. */
	let { invoice, client, settings }: Props = $props();

	const baseNote = $derived(invoice.amountsIn === 'base');
	const cash = (value: number) => money(value, invoice.currencySymbol);
	const base = $derived(subtotal(invoice));
	const taxesBase = $derived(taxesTotal(invoice));
	const taxLines = $derived(taxAmountsByKey(invoice.taxes, base, invoice.amountsVersion));
	const withheld = $derived(invoice.withholdings.length > 0);
	const received = $derived(invoice.direction === 'received');
	const nonFiscal = $derived(!received && !invoice.fiscal);
	const number = $derived(invoice.invoiceNumber.trim());
	const supplierRef = $derived(received ? invoice.supplierReference.trim() : '');
	const paid = $derived(invoice.status === 'PAGADA');
	const voided = $derived(invoice.status === 'ANULADA');
	const stampWord = $derived(t(received ? 'sheet.stamp_paid' : 'sheet.stamp_collected'));
	const stampDetail = $derived(
		invoice.payment
			? [displayDate(invoice.payment.date), invoice.payment.reference ? t('sheet.stamp_ref', { reference: invoice.payment.reference }) : ''].filter(Boolean).join(' · ')
			: ''
	);
	const notes = $derived(invoice.notes.trim());
	const withRate = $derived(needsExchangeRate(invoice));
	const parties = $derived(sheetParties(invoice.direction, settings, client));
	const agent = $derived(withholdingAgent(invoice.direction, settings, client));
</script>

<div class="sheet-frame">
<article class="sheet">
	{#if voided}
		<div class="watermark" aria-hidden="true" data-testid="sheet-void"><span>{t('sheet.stamp_void')}</span></div>
	{/if}
	<div class="columns">
		<div>
			{#if parties.header.name}
				<div class="issuer">{parties.header.name}</div>
				{#each parties.header.lines as line, i (i)}<div class="muted-line">{line}</div>{/each}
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
			{#if received}
				<div class="supplier-ref" data-testid="sheet-supplier-ref">{#if supplierRef}{t('sheet.supplier_ref', { reference: supplierRef })}{:else}<em class="paper-muted">{t('sheet.supplier_ref', { reference: '—' })}</em>{/if}</div>
			{/if}
		</div>
	</div>

	<div class="columns">
		<div>
			<div class="caption">{t(received ? 'sheet.paid_to' : 'sheet.collected_from')}</div>
			{#if parties.billTo.name}
				<strong>{parties.billTo.name}</strong>
				{#each parties.billTo.lines as line, i (i)}<div class="muted-line">{line}</div>{/each}
			{:else}
				<em class="paper-muted">{t(received ? 'sheet.select_supplier' : 'sheet.select_client')}</em>
			{/if}
		</div>
		<div class="details">
			<div class="caption">{t('sheet.details').toUpperCase()}</div>
			<dl>
				<dt>{t('sheet.issue_date')}</dt>
				<dd>{displayDate(invoice.date)}</dd>
				<dt>{t('sheet.currency')}</dt>
				<dd>{invoice.currencyCode}</dd>
				{#if baseNote}
					<dt>{t('sheet.amounts_in')}</dt>
					<dd data-testid="sheet-amounts-base">{t('sheet.amounts_base', { code: invoice.rateCurrencyCode })}</dd>
				{/if}
				{#if withRate}
					<dt>{t('sheet.exchange_rate')}</dt>
					<dd data-testid="sheet-rate">
						1 {invoice.rateCurrencyCode} = {rate(invoice.exchangeRate)} {invoice.currencyCode}
						{#if invoice.exchangeRateSource}{' '}<span class="rate-source">({t(`rate_source.${invoice.exchangeRateSource}`)})</span>{/if}
					</dd>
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
					<td class="description">
						{item.description}
						<div class="stacked paper-muted" data-testid="sheet-item-stack">
							{amount(item.quantity)} × {cash(item.unitPrice)}
							{#if baseNote && item.baseUnitPrice != null}<span>({money(item.baseUnitPrice, invoice.rateCurrencySymbol)})</span>{/if}
						</div>
					</td>
					<td class="num">{amount(item.quantity)}</td>
					<td class="num">
						{cash(item.unitPrice)}
						{#if baseNote && item.baseUnitPrice != null}<div class="paper-muted base-price" data-testid="sheet-base-price">{money(item.baseUnitPrice, invoice.rateCurrencySymbol)}</div>{/if}
					</td>
					<td class="num">{cash(itemSubtotal(item, invoice.amountsVersion))}</td>
				</tr>
			{:else}
				<tr>
					<td colspan="4" class="no-items"><em class="paper-muted">{t('sheet.no_items')}</em></td>
				</tr>
			{/each}
		</tbody>
	</table>
</div>
	<div class="bottom">
	<div class="stamp-slot">
		{#if paid}
			<div class="stamp" data-testid="sheet-stamp">
				<div class="big">{stampWord}</div>
				{#if stampDetail}<div class="small">{stampDetail}</div>{/if}
			</div>
		{/if}
	</div>
	<div class="totals">
		<div class="total-row">
			<span class="paper-muted">{t('totals.subtotal')}</span>
			<span class="num">{cash(base)}</span>
		</div>
		{#each invoice.taxes as tax, i (i)}
			<div class="total-row">
				<span class="paper-muted">{tax.name} ({percent(tax.rate)})</span>
				<span class="num">{cash(taxAmount(tax, base, invoice.amountsVersion))}</span>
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
					<span class="paper-muted">{withholdingLabel(item, t, invoice, invoice.taxes)}</span>
					<span class="num">{deduction(withholdingAmount(item, base, taxesBase, invoice, taxLines), cash)}</span>
				</div>
				{@const formula = taxUnitFormula(item, invoice.amountsVersion, t)}
				{#if formula}
					<div class="total-row"><span class="paper-muted">{formula}</span></div>
				{/if}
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
			<div class="total-row paper-muted" data-testid="sheet-reference">
				<span>{t(invoice.amountsIn === 'base' ? 'totals.fixed_in' : 'totals.approx_in', { code: invoice.rateCurrencyCode })}</span>
				<span class="num">{money(withheld ? amountDueInRateCurrency(invoice) : totalInRateCurrency(invoice), invoice.rateCurrencySymbol)}</span>
			</div>
		{/if}
	</div>
	</div>

	{#if notes}
		<div class="notes">
			<div class="caption">{t('sheet.notes').toUpperCase()}</div>
			<p class="paper-muted">{notes}</p>
		</div>
	{/if}
</article>
</div>

<style>
	/* The sheet adapts to the width it is given (editor preview column, modal, phone), not to the viewport. */
	.sheet-frame {
		container: sheet / inline-size;
		width: 100%;
		min-width: 0;
	}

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
		position: relative;
		overflow: hidden;
	}

	/* Voided: diagonal mark across the whole sheet, over the content but faint so text stays readable. */
	.watermark {
		position: absolute;
		inset: 0;
		display: flex;
		align-items: center;
		justify-content: center;
		pointer-events: none;
		z-index: 1;
	}

	.watermark span {
		transform: rotate(-30deg);
		font-size: clamp(36px, 12vw, 84px);
		font-weight: 900;
		letter-spacing: 0.14em;
		color: var(--paper-void, #b91c1c);
		opacity: 0.18;
		border: 6px solid var(--paper-void, #b91c1c);
		border-radius: 10px;
		padding: 0 18px;
	}

	.supplier-ref {
		margin-top: 2px;
		font-size: 12px;
		font-weight: 700;
		letter-spacing: 0.04em;
		overflow-wrap: anywhere;
	}

	/* Totals on the right; the empty space on their left holds the paid stamp, in flow. */
	.bottom {
		display: flex;
		align-items: center;
		gap: var(--space-md);
	}

	.stamp-slot {
		flex: 1;
		min-width: 0;
		display: flex;
		justify-content: center;
		/* Room for the corners the tilt pushes out of the box, so it never touches neighbours. */
		padding: 28px 14px;
	}

	.stamp {
		transform: rotate(-10deg);
		border: 3px double var(--paper-ok, #15803d);
		border-radius: 6px;
		color: var(--paper-ok, #15803d);
		padding: 4px 12px;
		text-align: center;
		max-width: 100%;
	}

	.stamp .big {
		font-size: 20px;
		font-weight: 900;
		letter-spacing: 0.12em;
	}

	.stamp .small {
		font-size: 11px;
		font-weight: 600;
		overflow-wrap: anywhere;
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

	/* The details column is a container: in a narrow sheet the value gets the full width under its label. */
	.details {
		container-type: inline-size;
		min-width: 0;
	}

	.rate-source {
		color: var(--paper-muted);
		font-weight: 400;
		font-size: 11.5px;
	}

	@container (max-width: 250px) {
		dl {
			grid-template-columns: minmax(0, 1fr);
		}

		dt {
			margin-top: 4px;
		}

		.rate-source {
			display: block;
		}
	}

	dd {
		margin: 0;
		font-weight: 700;
	}

	.items-scroll {
		container-type: inline-size;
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

	.stacked {
		display: none;
		font-size: 12px;
		white-space: nowrap;
	}

	/* A narrow sheet (a phone) keeps description and amount side by side: quantity and price stack under the description. */
	@container (max-width: 420px) {
		.items th:nth-child(2),
		.items th:nth-child(3),
		.items tbody td:nth-child(2):not([colspan]),
		.items tbody td:nth-child(3):not([colspan]) {
			display: none;
		}

		.stacked {
			display: block;
		}
	}

	.no-items {
		text-align: center;
		padding: var(--space-md) 8px;
	}

	.totals {
		flex: none;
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

	@container sheet (max-width: 459px) {
		.columns {
			grid-template-columns: minmax(0, 1fr);
		}

		.bottom {
			flex-direction: column;
			align-items: stretch;
		}

		.stamp-slot:empty,
		.stamp-slot:not(:has(*)) {
			display: none;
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
			font-size: 11px;
		}

		.items td.num {
			font-size: 11.5px;
		}
	}

	@container sheet (max-width: 659px) {
		.sheet {
			padding: 28px;
		}
	}

	@container sheet (max-width: 519px) {
		.sheet {
			padding: 20px;
		}
	}

	/* Narrow sheets: tighter cells let the four columns, "Importe" included, fit without sideways scrolling. */
	@container sheet (max-width: 399px) {
		.sheet {
			padding: 14px;
		}

		.description {
			min-width: 0;
		}

		.items th,
		.items td {
			padding: 6px 3px;
		}

		.items th {
			font-size: 11px;
		}

		.items td.num {
			font-size: 11px;
		}
	}
</style>
