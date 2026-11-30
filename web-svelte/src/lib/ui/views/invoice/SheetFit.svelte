<script lang="ts">
	import type { Snippet } from 'svelte';

	/**
	 * Shows a sheet at its design width (620 px: the detail layout with two header and party columns) and scales it down to the space it is given, so a narrow
	 * preview keeps the exact layout of the invoice detail instead of reflowing. Below `minWidth` the
	 * scaled text would be unreadable, so the sheet reflows to the available width as before.
	 */
	let {
		children,
		designWidth = 620,
		minWidth = 400,
		scaled = $bindable(false)
	}: { children: Snippet; designWidth?: number; minWidth?: number; scaled?: boolean } = $props();

	let frame: HTMLDivElement | undefined = $state();
	let page: HTMLDivElement | undefined = $state();
	let available = $state(0);
	let pageHeight = $state(0);

	const fits = $derived(available >= minWidth);
	const scale = $derived(fits ? Math.min(1, available / designWidth) : 1);

	$effect(() => {
		scaled = fits && scale < 0.999;
	});

	$effect(() => {
		if (!frame || !page) return;
		const observer = new ResizeObserver(() => {
			available = frame!.clientWidth;
			pageHeight = page!.offsetHeight;
		});
		observer.observe(frame);
		observer.observe(page);
		return () => observer.disconnect();
	});
</script>

<div bind:this={frame} class="fit" style:height={fits && pageHeight ? `${Math.ceil(pageHeight * scale)}px` : null} data-scale={scale.toFixed(3)}>
	<div bind:this={page} class="page" class:scaled={fits} style:width={fits ? `${designWidth}px` : null} style:transform={fits && scale < 1 ? `scale(${scale})` : null}>
		{@render children()}
	</div>
</div>

<style>
	.fit {
		width: 100%;
		min-width: 0;
		overflow: hidden;
	}

	/* Scaled, the page fills the frame from its left edge; at full size (wide frames) it is centered like in the detail. */
	.page.scaled {
		transform-origin: top left;
		margin-inline: auto;
	}

	/* Too narrow to scale readably: the sheet reflows to the frame width. */
	.page:not(.scaled) {
		width: 100%;
	}
</style>
