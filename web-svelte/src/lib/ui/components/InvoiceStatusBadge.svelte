<script module lang="ts">
	import type { InvoiceStatus } from '#lib/domain';
	import type { IconName } from './icon-paths';

	/** Each status carries an icon besides its color, so the meaning does not rely on color alone. */
	export const INVOICE_STATUS_ICON: Record<InvoiceStatus, IconName> = {
		PAGADA: 'ok',
		PENDIENTE: 'clock',
		ANULADA: 'void'
	};
</script>

<script lang="ts">
	import type { InvoiceDirection } from '#lib/domain';
	import { INVOICE_STATUS_TONE, invoiceStatusLabel } from '../labels';
	import Icon from './Icon.svelte';

	let { status, direction = 'issued' }: { status: InvoiceStatus; direction?: InvoiceDirection } = $props();
</script>

<span class="badge {INVOICE_STATUS_TONE[status]}"><Icon name={INVOICE_STATUS_ICON[status]} size="12px" />{invoiceStatusLabel(status, direction)}</span>
