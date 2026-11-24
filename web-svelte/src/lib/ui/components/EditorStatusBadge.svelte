<script lang="ts">
	import { t } from '#lib/i18n/index.svelte';
	import type { EditorStatus } from '../editor.svelte';

	const TONE: Record<EditorStatus, string> = { draft: '', unsaved: 'warning', issued: 'success' };
	const KEY: Record<EditorStatus, string> = { draft: 'status.draft', unsaved: 'status.unsaved', issued: 'status.issued' };

	let { status }: { status: EditorStatus } = $props();
</script>

<span class="badge {TONE[status]}">{t(KEY[status])}</span>
