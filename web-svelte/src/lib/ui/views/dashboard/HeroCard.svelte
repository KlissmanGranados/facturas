<script lang="ts">
	import Skeleton from '../../components/Skeleton.svelte';

	interface Props {
		label: string;
		value: string;
		note: string;
		tone: 'success' | 'danger';
		loading: boolean;
		receivableLabel: string;
		receivableValue: string;
		payableLabel: string;
		payableValue: string;
	}

	let { label, value, note, tone, loading, receivableLabel, receivableValue, payableLabel, payableValue }: Props = $props();
</script>

<section class="card hero {tone}" data-testid="kpi-hero" aria-label={label}>
	<div class="label">{label}</div>
	{#if loading}
		<div class="value"><Skeleton width="10ch" height="1.1em" /></div>
	{:else}
		<div class="value">{value}</div>
	{/if}
	<p class="note muted">{note}</p>
	<dl class="subtotals">
		<div>
			<dt>{receivableLabel}</dt>
			<dd>{#if loading}<Skeleton width="6ch" height="1em" />{:else}{receivableValue}{/if}</dd>
		</div>
		<div>
			<dt>{payableLabel}</dt>
			<dd>{#if loading}<Skeleton width="6ch" height="1em" />{:else}{payableValue}{/if}</dd>
		</div>
	</dl>
</section>

<style>
	.hero {
		display: flex;
		flex-direction: column;
		gap: var(--space-xs, 4px);
		min-width: 0;
	}

	.label {
		font-size: 13px;
		color: var(--text-muted);
	}

	.value {
		font-size: clamp(28px, 9vw, 36px);
		font-weight: 700;
		line-height: 1.15;
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}

	.success .value {
		color: var(--success);
	}

	.danger .value {
		color: var(--danger);
	}

	.note {
		margin: 0;
		font-size: 12px;
	}

	.subtotals {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: var(--space-md);
		margin: var(--space-sm) 0 0;
		padding-top: var(--space-sm);
		border-top: 1px solid var(--border);
	}

	dt {
		font-size: 12.5px;
		color: var(--text-muted);
	}

	dd {
		margin: 0;
		font-size: 16px;
		font-weight: 600;
		font-variant-numeric: tabular-nums;
		overflow-wrap: anywhere;
	}
</style>
