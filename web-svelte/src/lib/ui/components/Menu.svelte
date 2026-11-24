<script lang="ts">
	import type { Snippet } from 'svelte';
	import { icons } from '../icons';

	interface Props {
		label: string;
		/** Menu items; call `close()` from them when needed (any click closes it). */
		children: Snippet;
		trigger?: Snippet;
	}

	let { label, children, trigger }: Props = $props();
	let open = $state(false);
	let root: HTMLDivElement | undefined = $state();

	function onwindowclick(event: MouseEvent) {
		if (open && root && !root.contains(event.target as Node)) open = false;
	}

	function onkeydown(event: KeyboardEvent) {
		if (open && event.key === 'Escape') open = false;
	}
</script>

<svelte:window onclick={onwindowclick} {onkeydown} />

<div class="menu" bind:this={root}>
	<button type="button" class="btn btn-icon" title={label} aria-label={label} aria-haspopup="menu" aria-expanded={open} onclick={() => (open = !open)}>
		{#if trigger}{@render trigger()}{:else}{icons.more}{/if}
	</button>
	{#if open}
		<!-- svelte-ignore a11y_click_events_have_key_events -->
		<div class="menu-list" role="menu" tabindex="-1" onclick={() => (open = false)}>
			{@render children()}
		</div>
	{/if}
</div>
