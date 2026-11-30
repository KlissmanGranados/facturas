<script lang="ts">
	import type { Snippet } from 'svelte';
	import Skeleton from '../../components/Skeleton.svelte';

	interface Props {
		testid: string;
		title: string;
		monthLabel: string;
		monthValue: string;
		monthNote?: string | null;
		totalLine: string;
		countLine: string;
		tone: 'accent' | 'danger';
		loading: boolean;
		footer?: Snippet;
	}

	let { testid, title, monthLabel, monthValue, monthNote = null, totalLine, countLine, tone, loading, footer }: Props = $props();
</script>

<section class="card compact {tone}" data-testid={testid} aria-label={title}>
	<h3 class="title">{title}</h3>
	<div class="label">{monthLabel}</div>
	{#if loading}
		<div class="value"><Skeleton width="8ch" height="1.1em" /></div>
		<Skeleton width="60%" height="1em" />
	{:else}
		<div class="value">{monthValue}</div>
		{#if monthNote}<div class="secondary muted pre">{monthNote}</div>{/if}
		<div class="secondary muted">{totalLine}</div>
		<div class="secondary muted">{countLine}</div>
	{/if}
	{#if footer}<div class="footer">{@render footer()}</div>{/if}
</section>

<style>
	.compact {
		display: flex;
		flex-direction: column;
		gap: 2px;
		min-width: 0;
	}

	.title {
		margin: 0;
		font-size: 13px;
		font-weight: 600;
		color: var(--accent-hover);
	}

	.danger .title {
		color: var(--danger);
	}

	.label {
		font-size: 12.5px;
		color: var(--text-muted);
	}

	.value {
		font-size: 22px;
		font-weight: 700;
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}

	.secondary {
		font-size: 12.5px;
		font-variant-numeric: tabular-nums;
	}

	.pre {
		white-space: pre-line;
	}

	.footer {
		margin-top: var(--space-xs, 4px);
	}
</style>
