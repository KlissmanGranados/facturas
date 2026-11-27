<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { tick, type Snippet } from 'svelte';
	import { placePopover } from './popover';

	interface Props {
		/** Tooltip and accessible name of the trigger. */
		label: string;
		/** Classes of the trigger button. */
		buttonClass?: string;
		/** Menu items; any click inside closes the menu. */
		children: Snippet;
		/** Content of the trigger button (defaults to the "more" icon). */
		trigger?: Snippet;
	}

	let { label, buttonClass = 'btn btn-icon', children, trigger }: Props = $props();

	let open = $state(false);
	let button: HTMLButtonElement | undefined = $state();
	let list: HTMLDivElement | undefined = $state();
	let position = $state('');

	/*
	 * The list is positioned against the viewport so it is not clipped by a
	 * scrolling table or dialog, and clamped so it never leaves the screen.
	 */
	async function place() {
		await tick();
		if (!button || !list) return;
		const rect = button.getBoundingClientRect();
		const spot = placePopover(rect, { width: list.offsetWidth, height: list.scrollHeight }, { width: window.innerWidth, height: window.innerHeight });
		position = `top: ${spot.top}px; left: ${spot.left}px; max-height: ${spot.maxHeight}px`;
	}

	function toggle() {
		open = !open;
		if (open) {
			position = 'visibility: hidden';
			void place();
		}
	}

	function close() {
		open = false;
	}

	function onscroll(event: Event) {
		if (open && !list?.contains(event.target as Node)) open = false;
	}

	function onwindowclick(event: MouseEvent) {
		const target = event.target as Node;
		if (open && !button?.contains(target) && !list?.contains(target)) open = false;
	}

	function onkeydown(event: KeyboardEvent) {
		if (open && event.key === 'Escape') {
			event.stopPropagation();
			open = false;
			button?.focus();
		}
	}
</script>

<svelte:window onclick={onwindowclick} {onkeydown} onresize={close} onscrollcapture={onscroll} />

<button
	type="button"
	class={buttonClass}
	title={label}
	aria-label={label}
	aria-haspopup="menu"
	aria-expanded={open}
	bind:this={button}
	onclick={toggle}
>
	{#if trigger}{@render trigger()}{:else}<Icon name="more" />{/if}
</button>
{#if open}
	<!-- svelte-ignore a11y_click_events_have_key_events -->
	<div class="menu-list floating" role="menu" tabindex="-1" style={position} bind:this={list} onclick={close}>
		{@render children()}
	</div>
{/if}

<style>
	.floating {
		position: fixed;
		right: auto;
		bottom: auto;
		z-index: 55;
		overflow-y: auto;
		max-width: calc(100vw - 16px);
	}
</style>
