<script lang="ts">
	import type { Snippet } from 'svelte';
	import Menu from '../../components/Menu.svelte';

	interface Props {
		/** Tooltip and accessible name of the trigger. */
		label: string;
		/** Classes of the trigger button. */
		buttonClass?: string;
		/** Heading of the bottom sheet shown on phones (for example the note number and client). */
		title?: string;
		/** Content of the trigger button. */
		trigger?: Snippet;
		/** Menu items; any click inside closes the menu. */
		children: Snippet;
		/** An action of this row is running: the trigger is disabled and busy. */
		busy?: boolean;
	}

	let { label, buttonClass = 'btn btn-icon', title, trigger, children, busy = false }: Props = $props();
</script>

<Menu {label} {buttonClass} {trigger} {busy} sheetTitle={title ?? ''}>
	{@render children()}
</Menu>
