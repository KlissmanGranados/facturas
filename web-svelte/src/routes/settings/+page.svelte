<script lang="ts">
	import { app } from '#lib/ui/app.svelte';
	import AdminSettingsView from '#lib/ui/views/AdminSettingsView.svelte';
	import SettingsView from '#lib/ui/views/SettingsView.svelte';

	const store = app();
</script>

{#if store.inAdmin}
	<AdminSettingsView />
{:else}
	<SettingsView />
{/if}
