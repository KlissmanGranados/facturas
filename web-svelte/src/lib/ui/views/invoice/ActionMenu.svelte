<script lang="ts">
	import { tick, type Snippet } from 'svelte';

	interface Props {
		/** Tooltip and accessible name of the trigger. */
		label: string;
		/** Classes of the trigger button. */
		buttonClass?: string;
		/** Content of the trigger button. */
		trigger: Snippet;
		/** Menu items; any click inside closes the menu. */
		children: Snippet;
	}

	let { label, buttonClass = 'btn btn-icon', trigger, children }: Props = $props();

	const GAP = 4;
	let open = $state(false);
	let button: HTMLButtonElement | undefined = $state();
	let list: HTMLDivElement | undefined = $state();
	let position = $state('');

	/*
	 * The list is positioned against the viewport so it is not clipped by a
	 * scrolling table or dialog; it opens upwards when there is no room below.
	 */
	async function place() {
		await tick();
		if (!button || !list) return;
		const rect = button.getBoundingClientRect();
		const right = window.innerWidth - rect.right;
		const below = window.innerHeight - rect.bottom - GAP;
		const vertical =
			list.offsetHeight > below && rect.top > below
				? `bottom: ${window.innerHeight - rect.top + GAP}px`
				: `top: ${rect.bottom + GAP}px`;
		position = `${vertical}; right: ${Math.max(right, 8)}px`;
	}

	function toggle() {
		open = !open;
		if (open) {
			position = 'visibility: hidden';
			void place();
		}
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
		}
	}

	function close() {
		open = false;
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
	{@render trigger()}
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
		top: auto;
		z-index: 55;
		max-height: 70vh;
		overflow-y: auto;
	}
</style>
