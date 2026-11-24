<script lang="ts">
	import { INVOICE_STATUSES, type InvoiceStatus } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { invoiceStatusLabel } from '../labels';

	interface Props {
		current: InvoiceStatus;
		/** Called with the picked status only when it differs from `current`. */
		onpick: (status: InvoiceStatus) => void;
	}

	let { current, onpick }: Props = $props();
</script>

<div class="menu-caption">{t('invoice_status.change')}</div>
{#each INVOICE_STATUSES as status (status)}
	<button type="button" role="menuitemradio" aria-checked={status === current} onclick={() => status !== current && onpick(status)}>
		{status === current ? '●' : '○'} {invoiceStatusLabel(status)}
	</button>
{/each}
