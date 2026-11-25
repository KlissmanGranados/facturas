<script lang="ts">
	import { INVOICE_STATUSES, type InvoiceDirection, type InvoiceStatus } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { invoiceStatusLabel } from '../labels';

	interface Props {
		current: InvoiceStatus;
		direction?: InvoiceDirection;
		/** Called with the picked status only when it differs from `current`. */
		onpick: (status: InvoiceStatus) => void;
	}

	let { current, direction = 'issued', onpick }: Props = $props();
</script>

<div class="menu-caption">{t('invoice_status.change')}</div>
{#each INVOICE_STATUSES as status (status)}
	<button type="button" role="menuitemradio" aria-checked={status === current} onclick={() => status !== current && onpick(status)}>
		{status === current ? '●' : '○'} {invoiceStatusLabel(status, direction)}
	</button>
{/each}
