<script lang="ts">
	import { untrack, type Snippet } from 'svelte';
	import { sectionExpanded } from './rules';

	interface Props {
		/** Base of the ids: `<id>-title` and `<id>-body`. */
		id: string;
		title: string;
		/** The one-line text shown while collapsed. */
		summary: string;
		/** Whether the section holds content when first shown; it then starts open. */
		hasContent?: boolean;
		/** A validation or save-blocking alert inside: the section opens and stays open. */
		alert?: boolean;
		/** Phones can fold the section; off (the default) it is the plain always-open card. */
		collapsible?: boolean;
		/** Controls beside the title; shown while the section is open. */
		actions?: Snippet;
		children: Snippet;
	}

	let { id, title, summary, hasContent = false, alert = false, collapsible = false, actions, children }: Props = $props();

	const QUERY = '(min-width: 640px)';
	let desktop = $state(typeof window === 'undefined' || !window.matchMedia ? true : window.matchMedia(QUERY).matches);
	// The default is decided once, when the section appears; typing afterwards never folds or unfolds it.
	const initial = untrack(() => hasContent);
	let choice = $state<boolean | null>(null);

	$effect(() => {
		const list = window.matchMedia(QUERY);
		const update = () => (desktop = list.matches);
		update();
		list.addEventListener('change', update);
		return () => list.removeEventListener('change', update);
	});

	$effect(() => {
		if (alert) choice = true;
	});

	const folds = $derived(collapsible && !desktop);
	const open = $derived(!collapsible || sectionExpanded({ desktop, hasContent: initial, alert, choice }));
</script>

<section class="card" class:folded={folds && !open}>
	<div class="head">
		<h2 class="section-title" id="{id}-title">
			{#if folds}
				<button type="button" class="toggle" aria-expanded={open} aria-controls="{id}-body" onclick={() => (choice = !open)}>
					<span>{title}</span>
					<svg class="chevron" viewBox="0 0 12 12" width="12" height="12" aria-hidden="true" focusable="false"><path d="M2 4l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" /></svg>
				</button>
			{:else}
				{title}
			{/if}
		</h2>
		{#if open && actions}{@render actions()}{/if}
	</div>
	{#if folds && !open}
		<p class="summary muted" data-testid="{id}-summary">{summary}</p>
	{/if}
	<div id="{id}-body" hidden={folds && !open}>
		{@render children()}
	</div>
</section>

<style>
	.head {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: var(--space-sm);
	}

	.section-title {
		display: block;
	}

	.toggle {
		display: inline-flex;
		align-items: center;
		gap: var(--space-sm);
		min-height: 44px;
		padding: 0;
		border: 0;
		background: none;
		color: inherit;
		font: inherit;
		cursor: pointer;
	}

	.chevron {
		transition: transform 0.15s ease;
	}

	.toggle[aria-expanded='true'] .chevron {
		transform: rotate(180deg);
	}

	@media (prefers-reduced-motion: reduce) {
		.chevron {
			transition: none;
		}
	}

	.summary {
		margin: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.folded {
		padding-bottom: var(--space-sm);
	}
</style>
