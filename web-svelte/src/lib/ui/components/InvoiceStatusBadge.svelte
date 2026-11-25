<script lang="ts">
	import type { InvoiceDirection, InvoiceStatus } from '#lib/domain';
	import { INVOICE_STATUS_TONE, invoiceStatusLabel } from '../labels';

	let { status, direction = 'issued' }: { status: InvoiceStatus; direction?: InvoiceDirection } = $props();
</script>

<span class="badge {INVOICE_STATUS_TONE[status]}">{invoiceStatusLabel(status, direction)}</span>
