<script lang="ts">
	import type { InvoiceStatus } from '#lib/domain';
	import { INVOICE_STATUS_TONE, invoiceStatusLabel } from '../labels';

	let { status }: { status: InvoiceStatus } = $props();
</script>

<span class="badge {INVOICE_STATUS_TONE[status]}">{invoiceStatusLabel(status)}</span>
