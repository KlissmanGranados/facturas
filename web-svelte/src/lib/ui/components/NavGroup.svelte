<script lang="ts">
	import { goto } from '$app/navigation';

	/** A link of the group, or an action (the "create" entries) when `onpick` is set. */
	export interface GroupItem {
		label: string;
		href?: string;
		onpick?: () => void;
	}

	interface Props {
		label: string;
		items: GroupItem[];
		active: boolean;
	}

	/** A top-bar menu that opens a short list of links and actions. */
	let { label, items, active }: Props = $props();

	let open = $state(false);
	let root: HTMLDivElement | undefined = $state();

	function pick(item: GroupItem) {
		open = false;
		if (item.onpick) item.onpick();
		else if (item.href) void goto(item.href);
	}

	function onwindowclick(event: MouseEvent) {
		if (open && root && !root.contains(event.target as Node)) open = false;
	}

	function onkeydown(event: KeyboardEvent) {
		if (open && event.key === 'Escape') open = false;
	}
</script>

<svelte:window onclick={onwindowclick} {onkeydown} />

<div class="group" bind:this={root}>
	<button type="button" class="tab" class:active aria-haspopup="menu" aria-expanded={open} onclick={() => (open = !open)}>
		{label} ▾
	</button>
	{#if open}
		<div class="menu-list" role="menu">
			{#each items as item (item.label)}
				<button type="button" role="menuitem" onclick={() => pick(item)}>{item.label}</button>
			{/each}
		</div>
	{/if}
</div>

<style>
	.group {
		position: relative;
	}

	.tab {
		padding: 8px 12px;
		border: 0;
		border-radius: 999px;
		background: transparent;
		font: inherit;
		color: var(--text-muted);
		font-weight: 600;
		white-space: nowrap;
		cursor: pointer;
	}

	.tab:hover {
		color: var(--text);
		background: var(--surface-alt);
	}

	.tab.active {
		color: var(--accent-hover);
		background: var(--accent-soft);
	}

	.menu-list {
		right: auto;
		left: 0;
	}
</style>
