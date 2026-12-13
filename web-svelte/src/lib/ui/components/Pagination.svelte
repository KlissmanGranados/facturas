<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { t } from '#lib/i18n/index.svelte';

	interface Props {
		/** Zero-based page, bindable. */
		page: number;
		pageSize: number;
		total: number;
		/** Adds first and last page buttons (for lists long enough to need them). */
		edges?: boolean;
		/** Called with the new zero-based page after a button moved it, for lists that read each page from the server. */
		onpage?: (page: number) => void;
	}

	let { page = $bindable(), pageSize, total, edges = false, onpage }: Props = $props();

	const pages = $derived(Math.max(Math.ceil(total / pageSize), 1));
	const current = $derived(Math.min(page, pages - 1));
	const from = $derived(total === 0 ? 0 : current * pageSize + 1);
	const to = $derived(Math.min((current + 1) * pageSize, total));

	function go(next: number) {
		page = next;
		onpage?.(next);
	}
</script>

<div class="pagination">
	<span class="muted">{t('pagination.showing', { from, to, total })}</span>
	<div class="row buttons">
		{#if edges}
			<button type="button" class="btn" data-testid="page-first" aria-label={t('pagination.first')} title={t('pagination.first')} disabled={current === 0} onclick={() => go(0)}><Icon name="first" /></button>
		{/if}
		<button type="button" class="btn" data-testid="page-previous" disabled={current === 0} onclick={() => go(current - 1)}><Icon name="previous" /> {t('pagination.previous')}</button>
		<span class="muted">{t('pagination.page', { page: current + 1, pages })}</span>
		<button type="button" class="btn" data-testid="page-next" disabled={current + 1 >= pages} onclick={() => go(current + 1)}>{t('pagination.next')} <Icon name="next" /></button>
		{#if edges}
			<button type="button" class="btn" data-testid="page-last" aria-label={t('pagination.last')} title={t('pagination.last')} disabled={current + 1 >= pages} onclick={() => go(pages - 1)}><Icon name="last" /></button>
		{/if}
	</div>
</div>

<style>
	.pagination {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-sm);
		flex-wrap: wrap;
		margin-top: var(--space-sm);
		font-size: 13px;
	}

	.buttons {
		flex-wrap: wrap;
	}
</style>
