<script lang="ts">
	import type { InvoiceDirection } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { listPath } from '../paths';

	/** Segmented Receivables / Payables tabs under the page title; each tab is the route of its list and shows its count once known. */
	let { direction, counts }: { direction: InvoiceDirection; counts?: Partial<Record<InvoiceDirection, number>> } = $props();

	const sides: { value: InvoiceDirection; label: () => string }[] = [
		{ value: 'issued', label: () => t('nav.receivables') },
		{ value: 'received', label: () => t('nav.payables') }
	];
</script>

<div class="segmented" role="tablist" aria-label={t('nav.direction_label')}>
	{#each sides as side (side.value)}
		{@const count = counts?.[side.value]}
		<a href={listPath(side.value)} role="tab" aria-selected={direction === side.value} class:active={direction === side.value}>
			{side.label()}
			{#if count !== undefined}<span class="count">{count}</span>{/if}
		</a>
	{/each}
</div>

<style>
	.segmented {
		display: inline-flex;
		padding: 3px;
		gap: 2px;
		border: 1px solid var(--border);
		border-radius: 999px;
		background: var(--surface-alt);
		align-self: flex-start;
	}

	a {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		min-height: 34px;
		padding: 0 16px;
		border-radius: 999px;
		color: var(--text-muted);
		font-weight: 600;
		text-decoration: none;
		white-space: nowrap;
	}

	.count {
		margin-left: 8px;
		padding: 0 7px;
		border-radius: 999px;
		background: var(--surface);
		color: var(--text-muted);
		font-size: 12px;
		font-variant-numeric: tabular-nums;
	}

	a.active .count {
		background: var(--on-accent);
		color: var(--accent-hover);
	}

	a:hover {
		color: var(--text);
	}

	a.active {
		background: var(--accent);
		color: var(--on-accent);
	}

	@media (pointer: coarse) {
		a {
			min-height: 44px;
		}
	}

	@media (max-width: 639px) {
		.segmented {
			display: flex;
			align-self: stretch;
		}

		a {
			flex: 1;
		}
	}
</style>
