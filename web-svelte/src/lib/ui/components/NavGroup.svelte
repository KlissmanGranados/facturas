<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { goto } from '$app/navigation';
	import Menu from './Menu.svelte';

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

	function pick(item: GroupItem) {
		if (item.onpick) item.onpick();
		else if (item.href) void goto(item.href);
	}
</script>

<Menu {label} buttonClass={active ? 'nav-group-tab active' : 'nav-group-tab'}>
	{#snippet trigger()}{label} <Icon name="chevronDown" size="0.9em" />{/snippet}
	{#each items as item (item.label)}
		<button type="button" role="menuitem" onclick={() => pick(item)}>{item.label}</button>
	{/each}
</Menu>

<style>
	/* The trigger is rendered by Menu, so its classes are not scoped to this component. */
	:global(.nav-group-tab) {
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

	:global(.nav-group-tab:hover) {
		color: var(--text);
		background: var(--surface-alt);
	}

	:global(.nav-group-tab.active) {
		color: var(--accent-hover);
		background: var(--accent-soft);
	}
</style>
