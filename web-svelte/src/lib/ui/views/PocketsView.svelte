<script lang="ts">
	import { page } from '$app/state';
	import { accountId } from '#lib/domain';
	import { app } from '../app.svelte';
	import { pocketIdFrom } from '../paths';
	import PocketDetail from './pockets/PocketDetail.svelte';
	import PocketList from './pockets/PocketList.svelte';

	const store = app();
	/** The open pocket lives in the address (`?id=`), so a reload and the Back button keep it. */
	const pocketId = $derived(pocketIdFrom(page.url.searchParams));
	const owner = $derived(store.account && accountId(store.account));
</script>

{#key owner}
	{#if pocketId === null}
		<PocketList />
	{:else}
		{#key pocketId}<PocketDetail {pocketId} />{/key}
	{/if}
{/key}
