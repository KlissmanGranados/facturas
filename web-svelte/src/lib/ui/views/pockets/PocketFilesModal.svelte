<script lang="ts">
	import { onMount } from 'svelte';
	import { displayDate, fileSize, type PocketAttachment, type PocketMovement } from '#lib/domain';
	import { locale, t } from '#lib/i18n/index.svelte';
	import { app } from '../../app.svelte';
	import Icon from '../../components/Icon.svelte';
	import Modal from '../../components/Modal.svelte';
	import Skeleton from '../../components/Skeleton.svelte';

	/** The receipts of a movement, to read them (editing the movement adds or removes them). */
	let { movement, onclose }: { movement: PocketMovement; onclose: () => void } = $props();

	const store = app();
	let files = $state<PocketAttachment[] | null>(null);

	onMount(async () => {
		const account = store.account;
		if (!account) return;
		const loaded = await store.take(store.pocketService.attachments(account, movement.pocketId, movement.id));
		if (loaded) files = loaded;
		else onclose();
	});

	async function open(attachment: PocketAttachment) {
		if (store.account) await store.take(store.pocketService.openAttachment(store.account, movement.pocketId, attachment));
	}
</script>

<Modal title={t('pockets.files_of', { date: displayDate(movement.bookedOn) })} width={440} {onclose}>
	{#if files === null}
		<Skeleton width="70%" height="1.2em" />
	{:else}
		<ul>
			{#each files as attachment (attachment.id)}
				<li>
					<button type="button" class="btn-link file" title={t('attachments.open')} onclick={() => open(attachment)}><Icon name="document" /> {attachment.fileName}</button>
					<span class="muted">{fileSize(attachment.sizeBytes, locale())}</span>
				</li>
			{/each}
		</ul>
	{/if}
</Modal>

<style>
	ul {
		display: grid;
		gap: var(--space-sm);
		margin: 0;
		padding: 0;
		list-style: none;
	}

	li {
		display: flex;
		justify-content: space-between;
		gap: var(--space-sm);
	}

	.file {
		min-width: 0;
		text-align: left;
		overflow-wrap: anywhere;
	}

	.muted {
		flex: none;
		font-size: var(--font-xs);
	}
</style>
