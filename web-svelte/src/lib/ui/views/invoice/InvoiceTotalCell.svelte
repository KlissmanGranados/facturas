<script lang="ts">
	import { total, totalIn, type Invoice } from '#lib/domain';
	import { app } from '#lib/ui/app.svelte';
	import { sameCurrency } from './rules';

	/** A note's total in its own currency, with the "≈" line in the account currency when it differs and converts. */
	let { invoice }: { invoice: Invoice } = $props();

	const store = app();
	const other = $derived(sameCurrency(invoice.currencyCode, store.settings.currencyCode) ? null : totalIn(invoice, store.settings.currencyCode));
</script>

<strong class="total-main">{store.invoiceMoney(invoice, total(invoice))}</strong>
{#if other !== null}
	<div class="muted small equivalent">≈ {store.money(other)}</div>
{/if}

<style>
	.small {
		font-size: 12px;
	}

	@media (max-width: 639px) {
		/* Amount hierarchy on cards: the total at 16px, its equivalence at 12px below, both right-aligned. */
		.total-main {
			font-size: 16px;
			line-height: 1.3;
		}

		.equivalent {
			font-weight: 400;
			text-align: right;
		}
	}
</style>
