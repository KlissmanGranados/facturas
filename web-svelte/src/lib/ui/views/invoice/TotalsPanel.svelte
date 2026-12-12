<script lang="ts">
	import {
		amountDue,
		amountDueInRateCurrency,
		deduction,
		money,
		needsExchangeRate,
		percent,
		subtotal,
		taxAmount,
		taxesTotal,
		total,
		totalInRateCurrency,
		taxAmountsByKey,
		withholdingAmount,
		type Invoice
	} from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { withholdingLabel } from './rules';

	/** Subtotal, taxes, total and the rate-currency equivalent of the editor draft. */
	let { invoice }: { invoice: Invoice } = $props();

	const cash = (value: number) => money(value, invoice.currencySymbol);
	const base = $derived(subtotal(invoice));
	const taxesBase = $derived(taxesTotal(invoice));
	const taxLines = $derived(taxAmountsByKey(invoice.taxes, base, invoice.amountsVersion));
	const withheld = $derived(invoice.withholdings.length > 0);
</script>

<div class="totals">
	<div class="line">
		<span class="muted">{t('totals.subtotal')}</span>
		<span class="num">{cash(base)}</span>
	</div>
	{#each invoice.taxes as tax, i (i)}
		<div class="line">
			<span class="muted">{tax.name} ({percent(tax.rate)})</span>
			<span class="num">{cash(taxAmount(tax, base, invoice.amountsVersion))}</span>
		</div>
	{/each}
	<div class="line" class:grand={!withheld}>
		<strong>{t('totals.total', { code: invoice.currencyCode })}</strong>
		<strong class="num">{cash(total(invoice))}</strong>
	</div>
	{#if withheld}
		{#each invoice.withholdings as item, i (i)}
			<div class="line">
				<span class="muted">{withholdingLabel(item, t, invoice, invoice.taxes)}</span>
				<span class="num">{deduction(withholdingAmount(item, base, taxesBase, invoice, taxLines), cash)}</span>
			</div>
		{/each}
		<div class="line grand">
			<strong>{t('totals.net_due', { code: invoice.currencyCode })}</strong>
			<strong class="num">{cash(amountDue(invoice))}</strong>
		</div>
	{/if}
	{#if needsExchangeRate(invoice) && invoice.exchangeRate > 0}
		<div class="line muted" data-testid="totals-reference">
			<span class="small">{t(invoice.amountsIn === 'base' ? 'totals.fixed_in' : 'totals.approx_in', { code: invoice.rateCurrencyCode })}</span>
			<span class="num">{money(withheld ? amountDueInRateCurrency(invoice) : totalInRateCurrency(invoice), invoice.rateCurrencySymbol)}</span>
		</div>
	{/if}
</div>

<style>
	.totals {
		margin-left: auto;
		width: min(340px, 100%);
		display: flex;
		flex-direction: column;
		gap: 4px;
	}

	.line {
		display: flex;
		justify-content: space-between;
		align-items: baseline;
		gap: var(--space-sm);
	}

	.grand .num {
		font-size: 20px;
	}

	.small {
		font-size: 12.5px;
	}
</style>
