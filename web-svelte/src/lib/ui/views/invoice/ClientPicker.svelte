<script lang="ts">
	import { tick } from 'svelte';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '#lib/ui/app.svelte';
	import { clientMatches } from './rules';

	/**
	 * Searchable client list bound to the editor's client; the query lives in the editor. An ARIA combobox: the
	 * closed trigger is a select-only combobox, the open search field is the editable one, and arrow keys move
	 * the active option (`aria-activedescendant`) while focus stays in the field.
	 */
	let { labelledby }: { labelledby: string } = $props();

	const store = app();
	const listId = 'editor-client-listbox';
	const optionId = (id: number) => `editor-client-option-${id}`;

	let open = $state(false);
	let root: HTMLDivElement | undefined = $state();
	let trigger: HTMLButtonElement | undefined = $state();
	let search: HTMLInputElement | undefined = $state();
	let active = $state(0);

	const editor = $derived(store.editor);
	const picked = $derived(store.client(editor.invoice.clientId));
	const received = $derived(editor.invoice.direction === 'received');
	const shown = $derived(store.clients.filter((client) => client.id !== null && clientMatches(client, editor.clientQuery)));
	const activeId = $derived(shown[active]?.id ?? null);

	async function show() {
		open = true;
		const selected = shown.findIndex((client) => client.id === editor.invoice.clientId);
		active = Math.max(selected, 0);
		await tick();
		search?.focus();
	}

	function close(refocus = false) {
		open = false;
		if (refocus) void tick().then(() => trigger?.focus());
	}

	function pick(id: number) {
		editor.invoice.clientId = id;
		delete editor.errors.client;
		editor.clientQuery = '';
		close(true);
	}

	function move(step: number) {
		if (shown.length === 0) return;
		active = (active + step + shown.length) % shown.length;
		void tick().then(() => (activeId === null ? null : document.getElementById(optionId(activeId))?.scrollIntoView({ block: 'nearest' })));
	}

	function onwindowclick(event: MouseEvent) {
		if (open && root && !root.contains(event.target as Node)) close();
	}

	function onkeydown(event: KeyboardEvent) {
		if (!open) return;
		if (event.key === 'Escape') {
			event.stopPropagation();
			close(true);
		} else if (event.key === 'ArrowDown') {
			event.preventDefault();
			move(1);
		} else if (event.key === 'ArrowUp') {
			event.preventDefault();
			move(-1);
		} else if (event.key === 'Enter' && event.target === search) {
			event.preventDefault();
			if (activeId !== null) pick(activeId);
		}
	}

	function ontriggerkey(event: KeyboardEvent) {
		if (!open && event.key === 'ArrowDown') {
			event.preventDefault();
			void show();
		}
	}

	// The list restarts at its first match whenever the query changes.
	$effect(() => {
		void editor.clientQuery;
		active = 0;
	});
</script>

<svelte:window onclick={onwindowclick} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="picker" bind:this={root} {onkeydown}>
	<button
		type="button"
		class="select trigger"
		role={open ? 'button' : 'combobox'}
		aria-haspopup="listbox"
		aria-expanded={open}
		aria-controls={listId}
		aria-labelledby={labelledby}
		aria-invalid={!open && editor.errors.client ? 'true' : undefined}
		aria-describedby={editor.errors.client ? 'editor-client-error' : undefined}
		bind:this={trigger}
		onclick={() => (open ? close() : void show())}
		onkeydown={ontriggerkey}
	>
		{picked ? `${picked.name} · ${picked.documentType} ${picked.documentNumber}` : received ? t('editor.select_supplier') : t('editor.select_client')}
	</button>
	{#if editor.errors.client}<p id="editor-client-error" class="field-error">{editor.errors.client}</p>{/if}
	{#if open}
		<div class="popup">
			<input
				class="input"
				type="search"
				role="combobox"
				aria-expanded="true"
				aria-controls={listId}
				aria-autocomplete="list"
				aria-activedescendant={activeId === null ? undefined : optionId(activeId)}
				aria-labelledby={labelledby}
				aria-invalid={editor.errors.client ? 'true' : undefined}
				aria-describedby={editor.errors.client ? 'editor-client-error' : undefined}
				bind:this={search}
				bind:value={editor.clientQuery}
				placeholder={t('editor.client_search')}
			/>
			<hr />
			<div class="options" id={listId} role="listbox" aria-labelledby={labelledby}>
				{#if store.clients.length === 0}
					<p class="warning">{received ? t('editor.no_suppliers') : t('editor.no_clients')}</p>
				{:else}
					{#each shown as client, index (client.id)}
						{@const id = client.id ?? 0}
						<button
							type="button"
							role="option"
							id={optionId(id)}
							tabindex="-1"
							aria-selected={editor.invoice.clientId === id}
							class:selected={editor.invoice.clientId === id}
							class:active={index === active}
							onmousedown={(event) => event.preventDefault()}
							onclick={() => pick(id)}
						>
							<span class="name">{client.name}</span>
							<span class="doc muted">{client.documentType} {client.documentNumber}</span>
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
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 1px;
		width: 100%;
		min-height: 44px;
		justify-content: center;
		text-align: left;
		border: 0;
		background: transparent;
		color: var(--text);
		font: inherit;
		padding: 7px 10px;
		border-radius: var(--radius-sm);
		cursor: pointer;
	}

	.name {
		overflow-wrap: anywhere;
	}

	.doc {
		font-size: 12.5px;
	}

	.options button:hover,
	.options button.active,
	.options button.selected {
		background: var(--surface-alt);
	}

	.options button.active {
		outline: 2px solid var(--accent);
		outline-offset: -2px;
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
