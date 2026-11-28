<script lang="ts">
	import Icon from './Icon.svelte';
	import type { IconName } from './icon-paths';
	import Skeleton from './Skeleton.svelte';
	interface Props {
		icon: IconName;
		label: string;
		value: string;
		note?: string | null;
		tone?: 'accent' | 'success' | 'warning' | 'danger';
		/** While the data is being fetched: a placeholder instead of the value (never a misleading zero). */
		loading?: boolean;
	}

	let { icon, label, value, note = null, tone = 'accent', loading = false }: Props = $props();
</script>

<div class="card stat {tone}">
	<span class="icon" aria-hidden="true"><Icon name={icon} /></span>
	<div>
		<div class="label">{label}</div>
		{#if loading}
			<div class="value"><Skeleton width="7ch" height="1.1em" /></div>
		{:else}
			<div class="value">{value}</div>
			{#if note}<div class="note">{note}</div>{/if}
		{/if}
	</div>
</div>

<style>
	.stat {
		display: flex;
		gap: var(--space-md);
		align-items: flex-start;
		min-width: 0;
	}

	.stat > div {
		min-width: 0;
	}

	.icon {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 42px;
		height: 42px;
		flex: none;
		border-radius: var(--radius-md);
		font-size: 20px;
		background: var(--accent-soft);
		color: var(--accent-hover);
	}

	.success .icon {
		background: var(--success-soft);
		color: var(--success);
	}

	.warning .icon {
		background: var(--warning-soft);
		color: var(--warning);
	}

	.danger .icon {
		background: var(--danger-soft);
		color: var(--danger);
	}

	.label {
		font-size: 12.5px;
		color: var(--text-muted);
	}

	.value {
		font-size: clamp(14px, 4.4vw, 21px);
		font-weight: 700;
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}

	@media (max-width: 639px) {
		.stat {
			gap: var(--space-sm);
		}

		.icon {
			width: 32px;
			height: 32px;
			font-size: 16px;
		}
	}

	@media (min-width: 640px) {
		.value {
			font-size: 21px;
		}
	}

	.note {
		font-size: 12px;
		color: var(--text-muted);
		white-space: pre-line;
	}
</style>
