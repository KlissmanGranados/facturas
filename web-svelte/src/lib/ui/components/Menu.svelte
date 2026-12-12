<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { setContext, tick, type Snippet } from 'svelte';
	import { MediaQuery } from 'svelte/reactivity';
	import { createWidthChange } from '../overlay-viewport';
	import BottomSheet from './BottomSheet.svelte';
	import { PHONE_QUERY, placePopover, rowTitle, SHEET_CONTEXT, type SheetContext } from './popover';

	interface Props {
		/** Tooltip and accessible name of the trigger. */
		label: string;
		/** Classes of the trigger button. */
		buttonClass?: string;
		/** Menu items; any click inside closes the menu. */
		children: Snippet;
		/** Content of the trigger button (defaults to the "more" icon). */
		trigger?: Snippet;
		/** Heading of the phone bottom sheet; the menu stays a popover on phones when absent. */
		sheetTitle?: string;
		/** An action of what the menu belongs to is running: the trigger is disabled and busy, so closing the menu on a pick still shows it. */
		busy?: boolean;
	}

	let { label, buttonClass = 'btn btn-icon', children, trigger, sheetTitle, busy = false }: Props = $props();

	const phone = new MediaQuery(PHONE_QUERY);
	// Menus inside a dialog stay popovers: the dialog and the sheet would fight over focus and Escape.
	let inDialog = $state(false);
	const sheet = $derived(phone.current && sheetTitle !== undefined && !inDialog);
	let heading = $state('');
	setContext<SheetContext>(SHEET_CONTEXT, {
		get active() {
			return sheet;
		}
	});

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
			inDialog = button?.closest('[role="dialog"], [role="alertdialog"]') != null;
			heading = sheetTitle || rowTitle(button) || label;
			position = 'visibility: hidden';
			void place();
		}
	}

	function close() {
		open = false;
	}

	// Mobile browsers also fire `resize` when the address bar collapses or the keyboard opens: only a change of width closes the menu.
	const widthChanged = createWidthChange(typeof window === 'undefined' ? 0 : window.innerWidth);
	function onresize() {
		if (widthChanged(window.innerWidth) && !sheet) close();
	}

	function onscroll(event: Event) {
		if (open && !sheet && !list?.contains(event.target as Node)) open = false;
	}

	function onwindowclick(event: MouseEvent) {
		const target = event.target as Node;
		if (open && !sheet && !button?.contains(target) && !list?.contains(target)) open = false;
	}

	function onkeydown(event: KeyboardEvent) {
		if (open && !sheet && event.key === 'Escape') {
			event.stopPropagation();
			open = false;
			button?.focus();
		}
	}
</script>

<svelte:window onclick={onwindowclick} {onkeydown} {onresize} onscrollcapture={onscroll} />

<button
	type="button"
	class={buttonClass}
	title={label}
	aria-label={label}
	aria-haspopup="menu"
	aria-expanded={open}
	aria-busy={busy}
	disabled={busy}
	bind:this={button}
	onclick={toggle}
>
	{#if trigger}{@render trigger()}{:else}<Icon name="more" />{/if}
</button>
{#if open && sheet}
	<BottomSheet title={heading} onclose={close}>
		<!-- svelte-ignore a11y_click_events_have_key_events -->
		<div class="menu-list in-sheet" role="menu" tabindex="-1" onclick={close}>
			{@render children()}
		</div>
	</BottomSheet>
{:else if open}
	<!-- svelte-ignore a11y_click_events_have_key_events -->
	<div class="menu-list floating" role="menu" tabindex="-1" style={position} bind:this={list} onclick={close}>
		{@render children()}
	</div>
{/if}

<style>
	.in-sheet {
		position: static;
		min-width: 0;
		padding: 0;
		border: 0;
		box-shadow: none;
		background: transparent;
	}

	.in-sheet :global(button),
	.in-sheet :global(a) {
		min-height: 48px;
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 0 12px;
	}

	.in-sheet :global(button.danger) {
		margin-top: 8px;
		border-top: 1px solid var(--border);
		border-radius: 0 0 var(--radius-sm) var(--radius-sm);
	}

	.floating {
		position: fixed;
		right: auto;
		bottom: auto;
		z-index: 55;
		overflow-y: auto;
		max-width: calc(100vw - 16px);
	}
</style>
