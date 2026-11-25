<script lang="ts">
	import type { InvoiceDirection } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import type { EditorStatus } from '../editor.svelte';

	const TONE: Record<EditorStatus, string> = { draft: '', unsaved: 'warning', issued: 'success' };
	const KEY: Record<EditorStatus, string> = { draft: 'status.draft', unsaved: 'status.unsaved', issued: 'status.issued' };

	let { status, direction = 'issued' }: { status: EditorStatus; direction?: InvoiceDirection } = $props();
</script>

<span class="badge {TONE[status]}">{t(status === 'issued' && direction === 'received' ? 'status.recorded' : KEY[status])}</span>
