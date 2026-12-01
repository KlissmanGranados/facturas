<script lang="ts">
	import { tick } from 'svelte';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '#lib/ui/app.svelte';
	import { icons } from '#lib/ui/icons';
	import { clientMatches } from './rules';

	/** Searchable client list bound to the editor's client; the query lives in the editor. */
	const store = app();

	let open = $state(false);
	let root: HTMLDivElement | undefined = $state();
	let search: HTMLInputElement | undefined = $state();

	const editor = $derived(store.editor);
	const picked = $derived(store.client(editor.invoice.clientId));
	const received = $derived(editor.invoice.direction === 'received');
	const shown = $derived(store.clients.filter((client) => client.id !== null && clientMatches(client, editor.clientQuery)));

	async function toggle() {
		open = !open;
		if (open) {
			await tick();
			search?.focus();
		}
	}

	function pick(id: number) {
		editor.invoice.clientId = id;
		delete editor.errors.client;
		editor.clientQuery = '';
		open = false;
	}

	function onwindowclick(event: MouseEvent) {
		if (open && root && !root.contains(event.target as Node)) open = false;
	}

	function onkeydown(event: KeyboardEvent) {
		if (open && event.key === 'Escape') {
			event.stopPropagation();
			open = false;
		}
	}
</script>

<svelte:window onclick={onwindowclick} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="picker" bind:this={root} {onkeydown}>
	<!-- aria-invalid on a button is not valid ARIA; the combobox rework (editor phase) turns the trigger into a combobox, where it is. -->
	<!-- svelte-ignore a11y_role_supports_aria_props_implicit -->
	<button
		type="button"
		class="select trigger"
		aria-haspopup="listbox"
		aria-expanded={open}
		aria-invalid={editor.errors.client ? 'true' : undefined}
		aria-describedby={editor.errors.client ? 'editor-client-error' : undefined}
		onclick={toggle}
	>
		{picked ? `${picked.name} · ${picked.documentType} ${picked.documentNumber}` : t('editor.select_client')}
	</button>
	{#if editor.errors.client}<p id="editor-client-error" class="field-error">{editor.errors.client}</p>{/if}
	{#if open}
		<div class="popup">
			<input
				class="input"
				type="search"
				bind:this={search}
				bind:value={editor.clientQuery}
				placeholder={t('editor.client_search')}
				aria-label={t('editor.client_search')}
			/>
			<hr />
			<div class="options" role="listbox" aria-label={received ? t('editor.select_supplier') : t('editor.select_client')}>
				{#if store.clients.length === 0}
					<p class="warning">{received ? t('editor.no_suppliers') : t('editor.no_clients')}</p>
				{:else}
					{#each shown as client (client.id)}
						{@const id = client.id ?? 0}
						<button type="button" role="option" aria-selected={editor.invoice.clientId === id} class:selected={editor.invoice.clientId === id} onclick={() => pick(id)}>
							{client.name}  ·  {client.documentType} {client.documentNumber}
						</button>
					{:else}
						<p class="muted">{t('editor.no_matches')}</p>
					{/each}
				{/if}
			</div>
		</div>
	{/if}
</div>

<style>
	.picker {
		position: relative;
	}

	.trigger {
		text-align: left;
		cursor: pointer;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.popup {
		position: absolute;
		left: 0;
		right: 0;
		top: calc(100% + 4px);
		z-index: 20;
		padding: 8px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		box-shadow: var(--shadow-lg);
	}

	hr {
		border: 0;
		border-top: 1px solid var(--border);
		margin: 8px 0 4px;
	}

	.options {
		display: flex;
		flex-direction: column;
		max-height: 300px;
		overflow-y: auto;
	}

	.options button {
		text-align: left;
		border: 0;
		background: transparent;
		color: var(--text);
		font: inherit;
		padding: 7px 10px;
		border-radius: var(--radius-sm);
		cursor: pointer;
		white-space: pre;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.options button:hover,
	.options button.selected {
		background: var(--surface-alt);
	}

	.options button.selected {
		color: var(--accent-hover);
		font-weight: 600;
	}

	p {
		margin: 6px 10px;
	}

	.warning {
		color: var(--warning);
	}
</style>
