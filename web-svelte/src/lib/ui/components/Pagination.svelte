<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { t } from '#lib/i18n/index.svelte';

	interface Props {
		/** Zero-based page, bindable. */
		page: number;
		pageSize: number;
		total: number;
	}

	let { page = $bindable(), pageSize, total }: Props = $props();

	const pages = $derived(Math.max(Math.ceil(total / pageSize), 1));
	const current = $derived(Math.min(page, pages - 1));
	const from = $derived(total === 0 ? 0 : current * pageSize + 1);
	const to = $derived(Math.min((current + 1) * pageSize, total));
</script>

<div class="pagination">
	<span class="muted">{t('pagination.showing', { from, to, total })}</span>
	<div class="row">
		<button type="button" class="btn" disabled={current === 0} onclick={() => (page = current - 1)}><Icon name="previous" /> {t('pagination.previous')}</button>
		<span class="muted">{t('pagination.page', { page: current + 1, pages })}</span>
		<button type="button" class="btn" disabled={current + 1 >= pages} onclick={() => (page = current + 1)}>{t('pagination.next')} <Icon name="next" /></button>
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
</style>
