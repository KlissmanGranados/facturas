<script lang="ts">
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

<div class="tabs" role="tablist" aria-label={label} tabindex="-1" onkeydown={keydown}>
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
	}

	.tab {
		flex: 1 0 auto;
		white-space: nowrap;
		min-height: 44px;
		padding: 0 var(--space-sm);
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
