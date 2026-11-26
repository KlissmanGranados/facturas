<script lang="ts">
	import type { InvoiceDirection } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { listPath } from '../paths';

	/** Segmented Receivables / Payables switch; each side is the route of its list. */
	let { direction }: { direction: InvoiceDirection } = $props();

	const sides: { value: InvoiceDirection; label: () => string }[] = [
		{ value: 'issued', label: () => t('nav.receivables') },
		{ value: 'received', label: () => t('nav.payables') }
	];
</script>

<nav class="segmented" aria-label={t('nav.direction_label')}>
	{#each sides as side (side.value)}
		<a href={listPath(side.value)} class:active={direction === side.value} aria-current={direction === side.value ? 'page' : undefined}>{side.label()}</a>
	{/each}
</nav>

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
		padding: 0 18px;
		border-radius: 999px;
		color: var(--text-muted);
		font-weight: 600;
		text-decoration: none;
		white-space: nowrap;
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
