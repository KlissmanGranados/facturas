<script module lang="ts">
	import type { Snippet } from 'svelte';

	export interface Column<R> {
		id: string;
		label: string;
		align?: 'start' | 'end';
		cell: Snippet<[R]>;
		/** Card title on phones (the first column when none is marked). */
		primary?: boolean;
		hideOnMobile?: boolean;
	}
</script>

<script lang="ts" generics="T">
	import { MediaQuery } from 'svelte/reactivity';
	import { t } from '#lib/i18n/index.svelte';
	import type { Selection } from '../selection.svelte';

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

	function rowId(row: T): number {
		return key(row) as number;
	}

	function indeterminate(node: HTMLInputElement) {
		node.indeterminate = selection?.state === 'partial';
	}

	function clicked(event: MouseEvent, row: T) {
		if (!onRowClick) return;
		// Controls inside the row (buttons, links, checkboxes) keep their own behaviour.
		if ((event.target as HTMLElement).closest('button, a, input, select, textarea, label')) return;
		onRowClick(row);
	}
</script>

{#if rows.length === 0 && empty}
	{@render empty()}
{:else if phone.current}
	<ul class="cards">
		{#each rows as row (key(row))}
			<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
			<li class="item" class:clickable={onRowClick} onclick={(event) => clicked(event, row)}>
				<div class="item-head">
					{#if selection}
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

	@media (pointer: coarse) {
		.check {
			min-width: 44px;
			min-height: 44px;
		}

		.item-head .check {
			margin: -10px 0 -10px -12px;
		}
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
