<script lang="ts">
	import { getContext } from 'svelte';
	import { INVOICE_STATUSES, type InvoiceDirection, type InvoiceStatus } from '#lib/domain';
	import Icon from './Icon.svelte';
	import { t } from '#lib/i18n/index.svelte';
	import { invoiceStatusLabel } from '../labels';
	import { SHEET_CONTEXT, type SheetContext } from './popover';

	interface Props {
		current: InvoiceStatus;
		direction?: InvoiceDirection;
		/** Called with the picked status only when it differs from `current`. */
		onpick: (status: InvoiceStatus) => void;
	}

	let { current, direction = 'issued', onpick }: Props = $props();

	/** Inside the phone bottom sheet the statuses are a segmented radio group instead of text bullets. */
	const inSheet = getContext<SheetContext | undefined>(SHEET_CONTEXT);
	const captionId = `status-caption-${Math.random().toString(36).slice(2, 9)}`;
</script>

{#if inSheet?.active}
	<div class="menu-caption" id={captionId}>{t('invoice_status.change')}</div>
	<div class="segmented" role="radiogroup" aria-labelledby={captionId}>
		{#each INVOICE_STATUSES as status (status)}
			<button
				type="button"
				role="radio"
				class:selected={status === current}
				aria-checked={status === current}
				onclick={() => status !== current && onpick(status)}
			>
				{invoiceStatusLabel(status, direction)}
			</button>
		{/each}
	</div>
{:else}
	<div class="menu-caption">{t('invoice_status.change')}</div>
	{#each INVOICE_STATUSES as status (status)}
		<button type="button" role="menuitemradio" aria-checked={status === current} onclick={() => status !== current && onpick(status)}>
			<span class="mark">{#if status === current}<Icon name="ok" />{/if}</span>
			{invoiceStatusLabel(status, direction)}
		</button>
	{/each}
{/if}

<style>
	.mark {
		display: inline-flex;
		width: 1em;
	}

	.segmented {
		display: flex;
		margin: 4px 12px 8px;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		overflow: hidden;
	}

	.segmented button {
		flex: 1;
		min-height: 48px;
		justify-content: center;
		padding: 0 8px;
		border: 0;
		border-radius: 0;
		background: transparent;
		color: var(--text);
		font: inherit;
		font-weight: 600;
		cursor: pointer;
	}

	.segmented button + button {
		border-left: 1px solid var(--border);
	}

	.segmented button.selected {
		background: var(--accent-soft);
		color: var(--accent-hover);
	}
</style>
