<script lang="ts">
	import { onMount, tick } from 'svelte';

	interface Tab {
		id: string;
		label: string;
	}

	interface Props {
		tabs: Tab[];
		/** Id of the selected tab. */
		value: string;
		/** Prefix of the element ids; panels use `${prefix}-panel-${id}`. */
		prefix: string;
		label: string;
	}

	let { tabs, value = $bindable(), prefix, label }: Props = $props();

	let strip = $state<HTMLDivElement>();
	/** Whether more tabs hide past the left / right edge of the strip (drives the edge fades). */
	let more = $state({ start: false, end: false });

	function measure() {
		if (!strip) return;
		more = {
			start: strip.scrollLeft > 1,
			end: strip.scrollLeft + strip.clientWidth < strip.scrollWidth - 1
		};
	}

	/** Scrolls the strip itself (never the page) so the selected tab is fully visible. */
	function reveal() {
		const tab = strip?.querySelector<HTMLElement>('[aria-selected="true"]');
		if (!strip || !tab) return;
		const left = tab.offsetLeft;
		if (left < strip.scrollLeft) strip.scrollLeft = left;
		else if (left + tab.offsetWidth > strip.scrollLeft + strip.clientWidth) strip.scrollLeft = left + tab.offsetWidth - strip.clientWidth;
		measure();
	}

	$effect(() => {
		void value;
		void tabs.length;
		void tick().then(reveal);
	});

	onMount(() => {
		if (!strip) return;
		const observer = new ResizeObserver(measure);
		observer.observe(strip);
		measure();
		return () => observer.disconnect();
	});

	/** Arrow keys, Home and End move the selection (automatic activation). */
	function keydown(event: KeyboardEvent) {
		const current = tabs.findIndex((tab) => tab.id === value);
		let next = current;
		if (event.key === 'ArrowRight') next = (current + 1) % tabs.length;
		else if (event.key === 'ArrowLeft') next = (current - 1 + tabs.length) % tabs.length;
		else if (event.key === 'Home') next = 0;
		else if (event.key === 'End') next = tabs.length - 1;
		else return;
		event.preventDefault();
		value = tabs[next].id;
		document.getElementById(`${prefix}-tab-${value}`)?.focus();
	}
</script>

<div
	class="tabs"
	class:more-start={more.start}
	class:more-end={more.end}
	role="tablist"
	aria-label={label}
	tabindex="-1"
	bind:this={strip}
	onscroll={measure}
	onkeydown={keydown}
>
	{#each tabs as tab (tab.id)}
		<button
			type="button"
			role="tab"
			id="{prefix}-tab-{tab.id}"
			class="tab"
			aria-selected={tab.id === value}
			aria-controls="{prefix}-panel-{tab.id}"
			tabindex={tab.id === value ? 0 : -1}
			onclick={() => (value = tab.id)}>{tab.label}</button>
	{/each}
</div>

<style>
	.tabs {
		display: flex;
		gap: 2px;
		border-bottom: 1px solid var(--border);
		/* Many or long labels scroll inside the bar instead of widening the page. */
		overflow-x: auto;
		min-width: 0;
		scrollbar-width: none;
		scroll-snap-type: x proximity;
		position: relative;
	}

	.tabs::-webkit-scrollbar {
		display: none;
	}

	/* A fade on the side that still has hidden tabs shows the strip scrolls. */
	.tabs.more-end {
		mask-image: linear-gradient(to right, #000 calc(100% - 28px), transparent);
	}

	.tabs.more-start {
		mask-image: linear-gradient(to left, #000 calc(100% - 28px), transparent);
	}

	.tabs.more-start.more-end {
		mask-image: linear-gradient(to right, transparent, #000 28px, #000 calc(100% - 28px), transparent);
	}

	.tab {
		flex: none;
		scroll-snap-align: start;
		white-space: nowrap;
		min-height: 44px;
		padding: 0 12px;
		border: 0;
		border-bottom: 2px solid transparent;
		background: none;
		color: var(--text-muted, inherit);
		font: inherit;
		font-weight: 600;
		cursor: pointer;
	}

	.tab[aria-selected='true'] {
		color: var(--accent-hover);
		border-bottom-color: var(--accent-hover);
	}
</style>
