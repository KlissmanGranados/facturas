<script module lang="ts">
	import type { Snippet } from 'svelte';
	import type { CardSlot } from './data-list';

	export interface Column<R> {
		id: string;
		label: string;
		align?: 'start' | 'end';
		cell: Snippet<[R]>;
		/** Card title on phones (the first column when none is marked). */
		primary?: boolean;
		hideOnMobile?: boolean;
		/** Opts the list into the compact phone card: where this column goes in it. */
		cardSlot?: CardSlot;
		/** Replaces `cell` inside the compact phone card. */
		cardCell?: Snippet<[R]>;
	}
</script>

<script lang="ts" generics="T">
	import { MediaQuery } from 'svelte/reactivity';
	import { t } from '#lib/i18n/index.svelte';
	import type { Selection } from '../selection.svelte';
	import { cardLayout, rowTap } from './data-list';

	interface Props {
		rows: T[];
		/** Stable identity of a row; must be a number when `selection` is used. */
		key: (row: T) => string | number;
		columns: Column<T>[];
		/** Per-row actions: last column on tablets and up, card footer on phones. */
		actions?: Snippet<[T]>;
		selection?: Selection;
		/** Buttons of the action bar shown while the selection has items. */
		bulkActions?: Snippet;
		onRowClick?: (row: T) => void;
		/** Shown instead of the list when there are no rows. */
		empty?: Snippet;
	}

	let { rows, key, columns, actions, selection, bulkActions, onRowClick, empty }: Props = $props();

	// Matches the 640px phone breakpoint (--bp-sm) of theme.css.
	const phone = new MediaQuery('max-width: 639px');
	const titleColumn = $derived(columns.find((column) => column.primary) ?? columns[0]);
	const detailColumns = $derived(columns.filter((column) => column !== titleColumn && !column.hideOnMobile));

	const layout = $derived(cardLayout(columns));

	function rowId(row: T): number {
		return key(row) as number;
	}

	function indeterminate(node: HTMLInputElement) {
		node.indeterminate = selection?.state === 'partial';
	}

	/** Phone cards show their checkbox only while the list is in selection mode. */
	const selecting = $derived(phone.current && !!selection?.selecting);

	function clicked(event: MouseEvent, row: T) {
		const tap = rowTap({ phone: phone.current, selecting: !!selection?.selecting, hasRowClick: !!onRowClick });
		if (tap === 'none') return;
		// Controls inside the row (buttons, links, checkboxes) keep their own behaviour.
		if ((event.target as HTMLElement).closest('button, a, input, select, textarea, label')) return;
		if (tap === 'toggle') selection?.toggle(rowId(row));
		else onRowClick?.(row);
	}
</script>

{#snippet selectBar()}
	{#if selection}
		<div class="select-bar">
			{#if selection.selecting}
				<span class="muted">{t('list.selected', { count: selection.count })}</span>
				<button type="button" class="btn" data-testid="selection-done" onclick={() => selection.exit()}>{t('list.select_done')}</button>
			{:else}
				<button type="button" class="btn" data-testid="selection-start" onclick={() => selection.enter()}>{t('list.select_mode')}</button>
			{/if}
		</div>
	{/if}
{/snippet}

{#if rows.length === 0 && empty}
	{@render empty()}
{:else if phone.current && layout.compact}
	{@render selectBar()}
	<ul class="cards">
		{#each rows as row (key(row))}
			<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
			<li class="item compact" class:clickable={onRowClick || selecting} class:picked={selecting && selection?.isSelected(rowId(row))} onclick={(event) => clicked(event, row)}>
				<div class="item-head">
					{#if selection && selecting}
						<label class="check">
							<input type="checkbox" aria-label={t('list.select_row')} checked={selection.isSelected(rowId(row))} onchange={() => selection.toggle(rowId(row))} />
						</label>
					{/if}
					<div class="title">
						{#each layout.title as column (column.id)}{@render (column.cardCell ?? column.cell)(row)}{/each}
					</div>
					{#if layout.badge.length > 0}
						<div class="badges">
							{#each layout.badge as column (column.id)}{@render (column.cardCell ?? column.cell)(row)}{/each}
						</div>
					{/if}
				</div>
				{#if layout.subtitle.length > 0}
					<div class="subtitle">
						{#each layout.subtitle as column (column.id)}{@render (column.cardCell ?? column.cell)(row)}{/each}
					</div>
				{/if}
				{#if layout.meta.length > 0 || layout.amount.length > 0 || actions}
					<div class="foot">
						<div class="meta">
							{#each layout.meta as column (column.id)}{@render (column.cardCell ?? column.cell)(row)}{/each}
						</div>
						<div class="amounts amount">
							{#each layout.amount as column (column.id)}{@render (column.cardCell ?? column.cell)(row)}{/each}
						</div>
						{#if actions}<div class="foot-actions">{@render actions(row)}</div>{/if}
					</div>
				{/if}
			</li>
		{/each}
	</ul>
{:else if phone.current}
	{@render selectBar()}
	<ul class="cards">
		{#each rows as row (key(row))}
			<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
			<li class="item" class:clickable={onRowClick || selecting} class:picked={selecting && selection?.isSelected(rowId(row))} onclick={(event) => clicked(event, row)}>
				<div class="item-head">
					{#if selection && selecting}
						<label class="check">
							<input type="checkbox" aria-label={t('list.select_row')} checked={selection.isSelected(rowId(row))} onchange={() => selection.toggle(rowId(row))} />
						</label>
					{/if}
					<div class="title" class:end={titleColumn.align === 'end'}>{@render titleColumn.cell(row)}</div>
				</div>
				{#each detailColumns as column (column.id)}
					<div class="row">
						<span class="label">{column.label}</span>
						<span class="value" class:amount={column.align === 'end'}>{@render column.cell(row)}</span>
					</div>
				{/each}
				{#if actions}
					<div class="item-actions">{@render actions(row)}</div>
				{/if}
			</li>
		{/each}
	</ul>
{:else}
	<div class="table-wrap">
		<table class="table">
			<thead>
				<tr>
					{#if selection}
						<th class="check-col">
							<label class="check">
								<input
									type="checkbox"
									aria-label={t('list.select_all')}
									title={t('list.select_all')}
									checked={selection.state === 'all'}
									{@attach indeterminate}
									onchange={() => selection.toggleAll()}
								/>
							</label>
						</th>
					{/if}
					{#each columns as column (column.id)}
						<th class:end={column.align === 'end'}>{column.label}</th>
					{/each}
					{#if actions}<th></th>{/if}
				</tr>
			</thead>
			<tbody>
				{#each rows as row (key(row))}
					<tr class:clickable={onRowClick} onclick={(event) => clicked(event, row)}>
						{#if selection}
							<td class="check-col">
								<label class="check">
									<input type="checkbox" aria-label={t('list.select_row')} checked={selection.isSelected(rowId(row))} onchange={() => selection.toggle(rowId(row))} />
								</label>
							</td>
						{/if}
						{#each columns as column (column.id)}
							<td class:end={column.align === 'end'} class:amount={column.align === 'end'}>{@render column.cell(row)}</td>
						{/each}
						{#if actions}
							<td class="actions-col">{@render actions(row)}</td>
						{/if}
					</tr>
				{/each}
			</tbody>
		</table>
	</div>
{/if}

{#if selection && selection.count > 0 && bulkActions}
	<div class="bulk-bar" role="region" aria-label={t('list.selected', { count: selection.count })}>
		<strong>{t('list.selected', { count: selection.count })}</strong>
		<div class="bulk-actions">{@render bulkActions()}</div>
	</div>
{/if}

<style>
	.end {
		text-align: right;
	}

	.amount {
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}

	.check {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		cursor: pointer;
	}

	.check-col {
		width: 1%;
	}

	.actions-col {
		white-space: nowrap;
		text-align: right;
	}

	@media (pointer: coarse), (max-width: 899px) {
		.check {
			min-width: 44px;
			min-height: 44px;
		}

		.item-head .check {
			margin: -10px 0 -10px -12px;
		}
	}

	.select-bar {
		display: flex;
		align-items: center;
		justify-content: flex-end;
		gap: var(--space-sm);
		margin-bottom: var(--space-sm);
	}

	.item.picked {
		border-color: var(--accent);
		background: var(--accent-soft);
	}

	.cards {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-sm);
	}

	.item {
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: 10px 12px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
	}

	.item.clickable {
		cursor: pointer;
	}

	.item-head {
		display: flex;
		align-items: flex-start;
		gap: var(--space-sm);
	}

	.title {
		flex: 1;
		min-width: 0;
		font-weight: 600;
		overflow-wrap: anywhere;
	}

	.row {
		display: flex;
		justify-content: space-between;
		align-items: baseline;
		gap: var(--space-md);
		min-height: 20px;
	}

	.label {
		flex: none;
		font-size: 12px;
		color: var(--text-faint);
	}

	.value {
		min-width: 0;
		text-align: right;
		overflow-wrap: anywhere;
	}

	.item.compact {
		gap: 2px;
	}

	.item.compact .title {
		display: flex;
		align-items: baseline;
		flex-wrap: wrap;
		gap: 4px 8px;
	}

	.badges {
		flex: none;
		display: flex;
		align-items: center;
		justify-content: flex-end;
		gap: 4px;
		max-width: 50%;
	}

	.subtitle {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--text-muted);
	}

	.foot {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: var(--space-sm);
		min-height: 24px;
	}

	.meta {
		flex: 0 1 auto;
		min-width: 0;
		font-size: 13px;
		color: var(--text-muted);
	}

	/* The amount takes the free space to the right of the date and keeps clear of it, wrapping the actions before touching it. */
	.amounts {
		flex: 1 1 auto;
		min-width: 0;
		font-weight: 700;
		text-align: right;
	}

	.foot-actions {
		flex: none;
		margin-left: auto;
	}

	/* Labelled actions (text buttons) take their own row instead of squeezing the meta line. */
	.foot-actions:has(:global(.labelled)) {
		flex: 1 0 100%;
		padding-top: 6px;
		margin-top: 2px;
		border-top: 1px solid var(--border);
	}

	.item-actions {
		display: flex;
		flex-wrap: wrap;
		justify-content: flex-end;
		gap: 6px;
		padding-top: 6px;
		margin-top: 2px;
		border-top: 1px solid var(--border);
	}

	.bulk-bar {
		position: sticky;
		bottom: 0;
		z-index: 10;
		display: flex;
		align-items: center;
		justify-content: space-between;
		flex-wrap: wrap;
		gap: var(--space-sm);
		margin-top: var(--space-sm);
		padding: 10px 14px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		box-shadow: var(--shadow-lg);
	}

	.bulk-actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-sm);
	}

	@media (max-width: 899px) {
		.bulk-bar {
			bottom: calc(var(--bottom-nav-height) + env(safe-area-inset-bottom));
		}
	}
</style>
