<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { tick, untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { amountsInProblem, billableItems, parseInvoiceDirection, pricedInvoice, withholdingsWithUnavailableCurrency } from '#lib/domain';
	import { AppError } from '#lib/application/errors';
	import { t } from '#lib/i18n/index.svelte';
	import { app, errorText } from '#lib/ui/app.svelte';
	import { editorIdFrom, editorPath, listPath, paths } from '#lib/ui/paths';
	import EditorStatusBadge from '#lib/ui/components/EditorStatusBadge.svelte';
	import ErrorState from '#lib/ui/components/ErrorState.svelte';
	import PageHeader from '#lib/ui/components/PageHeader.svelte';
	import Skeleton from '#lib/ui/components/Skeleton.svelte';
	import ClientPicker from './invoice/ClientPicker.svelte';
	import EditorDetailsCard from './invoice/EditorDetailsCard.svelte';
	import EditorExtras from './invoice/EditorExtras.svelte';
	import EditorItemsCard from './invoice/EditorItemsCard.svelte';
	import EditorTaxesCard from './invoice/EditorTaxesCard.svelte';
	import EditorWithholdingsCard from './invoice/EditorWithholdingsCard.svelte';
	import InvoiceSheet from './invoice/InvoiceSheet.svelte';
	import SheetFit from './invoice/SheetFit.svelte';
	import Modal from '#lib/ui/components/Modal.svelte';
	import { focusFirstInvalid } from './parts/forms';
	import { contactLine, editorDocument, lineErrorKey, liveTotalText, standingLineErrors, supplierReferenceMissing, saveBlockedReason, saveBlockedReasonShown, subtrahendAlertVisible } from './invoice/rules';

	const TOAST_GAP = 8;

	const store = app();
	const editor = $derived(store.editor);
	const draft = $derived(pricedInvoice(editorDocument(editor.invoice, editor.items)));
	const picked = $derived(store.client(editor.invoice.clientId));
	const contact = $derived(picked ? contactLine(picked) : '');
	const received = $derived(editor.invoice.direction === 'received');
	const title = $derived(
		editor.isEditing
			? t(received ? 'editor.title_edit_received' : 'editor.title_edit', { number: editor.invoice.invoiceNumber })
			: t(received ? 'editor.title_new_received' : 'editor.title_new')
	);
	const subtitle = $derived(
		t(editor.isDirty ? 'editor.subtitle_dirty' : editor.isEditing ? 'editor.subtitle_clean' : 'editor.subtitle_new')
	);

	const liveTotal = $derived(liveTotalText(draft, t('editor.live_total')));

	const PREVIEW_KEY = 'facturas.editor.previewCollapsed';
	let previewCollapsed = $state(readCollapsed());
	let previewScaled = $state(false);
	let previewExpanded = $state(false);

	function readCollapsed(): boolean {
		try {
			return localStorage.getItem(PREVIEW_KEY) === '1';
		} catch {
			return false;
		}
	}

	function togglePreview() {
		previewCollapsed = !previewCollapsed;
		try {
			localStorage.setItem(PREVIEW_KEY, previewCollapsed ? '1' : '0');
		} catch {
			// Storage can be blocked; the choice then lasts for this visit only.
		}
	}

	const blockedBySubtrahend = $derived(withholdingsWithUnavailableCurrency(editor.invoice).length > 0);
	let saving = $state(false);
	let errorBanner: HTMLDivElement | undefined = $state();
	let actionBar: HTMLDivElement | undefined = $state();
	let actionBarHeight = $state(0);
	const rawReason = $derived(saveBlockedReason(editor.invoice, saving));
	// A save attempted on this very editor; a fresh editor (after saving or discarding) starts quiet again.
	let attemptedOn = $state<unknown>(null);
	const touched = $derived(editor.isDirty || subtrahendAlertVisible(editor.items, editor.invoice.currencyCode, editor.initialCurrencyCode));
	const blockedReason = $derived(saveBlockedReasonShown(rawReason, touched, attemptedOn === editor) ? rawReason : null);

	// Toasts sit above the fixed action bar of phones (it has no bottom nav under it); the offset is removed with the editor.
	$effect(() => {
		const bar = actionBar;
		if (!bar || actionBarHeight === 0 || getComputedStyle(bar).position !== 'fixed') return;
		const bottom = Number.parseFloat(getComputedStyle(bar).bottom) || 0;
		document.documentElement.style.setProperty('--toast-bottom', `${bottom + Math.ceil(bar.getBoundingClientRect().height) + TOAST_GAP}px`);
		return () => document.documentElement.style.removeProperty('--toast-bottom');
	});

	// Read-only accounts cannot edit invoices.
	$effect(() => {
		if (store.signedIn && !store.canWrite) void goto(paths.home, { replaceState: true });
	});

	// A new draft follows the direction in the address (`?direction=received`), e.g. after a reload or an account switch.
	$effect(() => {
		const wanted = parseInvoiceDirection(page.url.searchParams.get('direction') ?? '');
		const current = store.editor;
		if (wantedId !== null || current.isEditing || current.isDirty || current.invoice.direction === wanted) return;
		untrack(() => store.resetEditor(wanted));
	});

	// A stored note lives at `?id=`: a reload or a pasted link loads it once the account data is in. The in-memory editor
	// (opened from the app) already holds it, so nothing is fetched then.
	const wantedId = $derived(editorIdFrom(page.url.searchParams));
	let missing = $state<number | null>(null);
	/** The address id already dealt with (matched by the open editor, loaded or failed): later editor changes do not reload it. */
	let settled = $state<number | null>(null);
	const waitingForNote = $derived(wantedId !== null && settled !== wantedId && editor.invoice.id !== wantedId && !editor.isDirty);

	async function loadWanted(id: number) {
		settled = id;
		missing = null;
		const opened = await store.openEditorFromAddress(id);
		if (!opened && wantedId === id) missing = id;
	}

	function retryWanted() {
		if (wantedId !== null) void loadWanted(wantedId);
	}

	$effect(() => {
		const id = wantedId;
		if (id === null) {
			settled = null;
			return;
		}
		if (!store.signedIn || !store.canWrite || store.dataStatus === 'idle' || store.dataStatus === 'loading' || settled === id) return;
		untrack(() => {
			if (store.editor.invoice.id === id || store.editor.isDirty) settled = id;
			else void loadWanted(id);
		});
	});

	// A stored note kept open without its id in the address (e.g. after a menu link) gets it back, so a reload keeps it.
	$effect(() => {
		const current = store.editor;
		if (wantedId !== null || !current.isEditing || page.url.pathname !== paths.editor) return;
		untrack(() => void goto(editorPath(current.invoice.direction, current.invoice.id), { replaceState: true }));
	});

	function onkeydown(event: KeyboardEvent) {
		if ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === 's') {
			event.preventDefault();
			void save();
		}
	}

	/**
	 * Saves the draft with its attachment changes. Attachment failures are
	 * reported apart because the invoice itself was saved; then the editor
	 * starts over and the saved invoice opens in the invoices list.
	 */
	async function save() {
		const account = store.account;
		if (saving || !account) return;
		const target = editor;
		const editing = target.isEditing;
		// Number fields already flagged while typing stay flagged; a billed line must also have a quantity above zero.
		const errors: Record<string, string> = standingLineErrors(target.errors);
		for (const item of billableItems(target.items)) {
			if (item.quantity <= 0) errors[lineErrorKey(item, 'quantity')] = t('editor.err_quantity_positive');
		}
		if (!store.client(target.invoice.clientId)) errors.client = t(target.invoice.direction === 'received' ? 'editor.supplier_required' : 'editor.client_required');
		if (supplierReferenceMissing(target.invoice)) errors.supplierReference = t('editor.supplier_reference_required');
		if (billableItems(target.items).length === 0) errors.items = t('editor.items_required');
		target.errors = errors;
		// An unusable withholding currency explains itself next to the save button; it is shown together with the missing fields.
		if (blockedBySubtrahend) attemptedOn = target;
		if (Object.keys(errors).length > 0) {
			target.error = null;
			// On phones the fields live in the edit pane; show it so the first invalid one can take focus.
			store.editorPane = 'edit';
			await focusFirstInvalid(document.querySelector('main'));
			return;
		}
		const amountsProblem = amountsInProblem(target.invoice, target.items);
		if (amountsProblem) {
			await showError(target, t(amountsProblem));
			return;
		}
		if (blockedBySubtrahend) {
			attemptedOn = target;
			return;
		}
		target.error = null;
		saving = true;
		let outcome;
		try {
			outcome = await store.invoiceService.save(
				account,
				$state.snapshot(target.invoice),
				$state.snapshot(target.items),
				[...target.pendingFiles],
				$state.snapshot(target.removedAttachments)
			);
		} catch (error) {
			const text = store.fail(error);
			if (text) await showError(target, text);
			return;
		} finally {
			saving = false;
		}
		const { invoice, problems } = outcome;
		store.toastOk(t(editing ? 'toast.invoice_updated' : 'toast.invoice_created', { number: invoice.invoiceNumber }));
		let expired = false;
		for (const problem of problems) {
			if (problem.isUnauthorized) expired = true;
			else store.toastError(errorText(problem));
		}
		if (expired) {
			store.report(new AppError({ kind: 'unauthorized', message: '' }));
			return;
		}
		target.pendingFiles = [];
		target.removedAttachments = [];
		await store.reload();
		store.resetEditor();
		await goto(listPath(invoice.direction));
		if (invoice.id !== null) await store.openDetail(invoice.id);
	}

	/** Shows a save error once, in the banner under the header (not also as a toast), scrolled into view. */
	async function showError(target: typeof editor, text: string) {
		target.error = text;
		await tick();
		errorBanner?.scrollIntoView({ block: 'nearest' });
	}

	/** Back to the invoices; the draft is dropped only once the editor was left (it may ask first). */
	async function cancel() {
		const list = listPath(editor.invoice.direction);
		await goto(list);
		if (page.url.pathname === list) store.resetEditor();
	}
</script>

<svelte:window {onkeydown} />

{#snippet saveButton(where: string)}
	<button
		type="button"
		class="btn btn-primary"
		title={blockedReason ? t(blockedReason) : t('editor.save_shortcut')}
		disabled={saving || (blockedBySubtrahend && blockedReason !== null)}
		aria-describedby={blockedReason ? `save-blocked-${where}` : undefined}
		onclick={save}
		>{t('editor.save')}{#if where === 'bar' && editor.isDirty}<span class="dirty-dot" data-testid="save-unsaved-dot" role="img" aria-label={t('editor.unsaved_dot')}></span>{/if}</button
	>
{/snippet}

{#snippet blockedNote(where: string)}
	{#if blockedReason}<span id="save-blocked-{where}" class="save-blocked" data-testid="save-blocked-reason">{t(blockedReason)}</span>{/if}
{/snippet}

{#snippet paneToggle()}
	<div class="segmented" role="group">
		<button type="button" aria-pressed={store.editorPane === 'edit'} onclick={() => (store.editorPane = 'edit')}>{t('editor.pane_edit')}</button>
		<button type="button" aria-pressed={store.editorPane === 'preview'} onclick={() => (store.editorPane = 'preview')}>
			{t('editor.pane_preview')}
		</button>
	</div>
{/snippet}

{#if missing !== null && missing === wantedId}
	<div class="page">
		<ErrorState message={t('editor.load_failed_message')} title={t('editor.load_failed_title')} onretry={retryWanted} />
		<p class="back"><a class="btn" href={paths.invoices}>{t('editor.back_to_notes')}</a></p>
	</div>
{:else if waitingForNote}
	<div class="page" aria-busy="true"><Skeleton rows={4} height="1.4em" label={t('state.loading')} /></div>
{:else}
<div class="page">
	<PageHeader {title} {subtitle} sticky>
		{#snippet badge()}<EditorStatusBadge status={editor.status} direction={editor.invoice.direction} />{/snippet}
		{#snippet actions()}
			<span class="header-save">{@render saveButton('header')}{@render blockedNote('header')}</span>
			<button type="button" class="btn" onclick={cancel}>{t('action.cancel')}</button>
			{#if previewScaled && !previewCollapsed}
				<button type="button" class="btn btn-icon header-expand" aria-label={t('editor.preview_expand')} title={t('editor.preview_expand')} onclick={() => (previewExpanded = true)}>
					<Icon name="expand" />
				</button>
			{/if}
			<button
				type="button"
				class="btn header-collapse"
				aria-expanded={!previewCollapsed}
				aria-controls="editor-preview"
				data-testid="preview-collapse"
				onclick={togglePreview}
			>
				{previewCollapsed ? t('editor.preview_show') : t('editor.preview_hide')}
			</button>
			<span class="header-toggle">{@render paneToggle()}</span>
		{/snippet}
	</PageHeader>

	{#if editor.error}
		<div class="alert" role="alert" bind:this={errorBanner}>{editor.error}</div>
	{/if}

	<div class="panes" data-pane={store.editorPane} data-collapsed={previewCollapsed}>
		<div class="stack form">
			<section class="card">
				<div class="head">
					<h2 id="editor-party-heading" class="section-title">{received ? t('counterparty.supplier') : t('sheet.bill_to')}</h2>
					<button
						type="button"
						class="btn-link"
						title={received ? t('editor.new_supplier_tip') : t('editor.new_client_tip')}
						onclick={() => store.openClientForm(null, true)}
					>
						<Icon name="add" /> {received ? t('editor.new_supplier') : t('clients.new')}
					</button>
				</div>
				<ClientPicker labelledby="editor-party-heading" />
				{#if contact}<p class="contact muted">{contact}</p>{/if}
			</section>
			<EditorDetailsCard />
			<EditorItemsCard />
			<EditorTaxesCard collapsible />
			<EditorWithholdingsCard collapsible attempted={attemptedOn === editor} />
			<EditorExtras />
		</div>
		<div class="preview" id="editor-preview" role="region" aria-label={t('editor.pane_preview')}>
			<SheetFit bind:scaled={previewScaled}>
				<InvoiceSheet invoice={draft} client={picked} settings={store.settings} />
			</SheetFit>
		</div>
	</div>

	<div class="action-bar" class:previewing={store.editorPane === 'preview'} bind:this={actionBar} bind:clientHeight={actionBarHeight}>
		<p class="live-total num" data-testid="editor-live-total" aria-live="polite">{liveTotal}</p>
		{#if blockedReason}<p class="bar-reason">{@render blockedNote('bar')}</p>{/if}
		<div class="bar-row">
			{@render saveButton('bar')}
			{@render paneToggle()}
		</div>
	</div>
</div>
{/if}

{#if previewExpanded}
	<Modal title={t('editor.pane_preview')} width="min(1000px, 90vw)" onclose={() => (previewExpanded = false)}>
		<InvoiceSheet invoice={draft} client={picked} settings={store.settings} />
	</Modal>
{/if}

<style>
	.panes {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		gap: var(--space-lg);
		align-items: start;
	}

	.form {
		min-width: 0;
	}

	/* The paper sits directly on the page: no card, caption or padding around it, so the sheet gets the whole column. */
	.preview {
		position: relative;
		min-width: 0;
	}

	.header-expand {
		display: none;
	}

	.head {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: var(--space-sm);
	}

	.contact {
		margin: 6px 0 0;
		font-size: 12.5px;
		white-space: pre-wrap;
	}

	.action-bar {
		display: none;
	}

	.header-collapse {
		display: none;
	}

	.dirty-dot {
		display: inline-block;
		width: 8px;
		height: 8px;
		margin-left: 8px;
		border-radius: 50%;
		background: var(--warning, #f5a524);
		box-shadow: 0 0 0 2px var(--surface);
		vertical-align: middle;
	}

	.live-total {
		margin: 0;
		font-size: 12.5px;
		font-weight: 700;
		text-align: right;
		overflow-wrap: anywhere;
	}

	.header-save {
		display: inline-flex;
		align-items: center;
		gap: var(--space-sm);
	}

	.save-blocked {
		font-size: 12.5px;
		color: var(--danger);
		max-width: 320px;
	}

	/* Two panes from 1210px; below that one pane at a time, chosen by the toggle. */
	@media (min-width: 1210px) {
		.panes {
			/* The form keeps room for the item description; the preview gets the rest and SheetFit scales the 700 px detail sheet into it. */
			grid-template-columns: minmax(560px, 1.2fr) minmax(440px, 1fr);
		}

		.panes[data-collapsed='true'] {
			grid-template-columns: minmax(0, 1fr);
		}

		.panes[data-collapsed='true'] .preview {
			display: none;
		}

		.preview {
			position: sticky;
			/* Below the sticky page header. */
			top: calc(var(--nav-height) + 96px);
			max-height: calc(100vh - var(--nav-height) - 112px);
			overflow-y: auto;
			scrollbar-gutter: stable;
			/* A fade at the bottom edge shows the sheet continues below; it disappears at the end of the scroll. */
			background:
				linear-gradient(transparent, var(--bg) 70%) center bottom / 100% 40px no-repeat local,
				linear-gradient(transparent, rgb(0 0 0 / 35%)) center bottom / 100% 28px no-repeat scroll,
				var(--bg);
		}

		.header-toggle {
			display: none;
		}

		.header-collapse,
		.header-expand {
			display: inline-flex;
		}
	}

	@media (max-width: 1209px) {
		.panes[data-pane='edit'] .preview,
		.panes[data-pane='preview'] .form {
			display: none;
		}
	}

	@media (max-width: 899px) {
		.header-save,
		.header-toggle {
			display: none;
		}

		.action-bar {
			position: fixed;
			left: 0;
			right: 0;
			bottom: env(safe-area-inset-bottom);
			z-index: 20;
			display: flex;
			flex-direction: column;
			gap: 4px;
			padding: 8px var(--space-md);
			background: var(--surface);
			border-top: 1px solid var(--border);
			box-shadow: var(--shadow-lg);
		}

		.bar-row {
			display: flex;
			align-items: center;
			justify-content: space-between;
			gap: var(--space-sm);
		}

		/* The reason sits on its own row above the buttons, clamped to two lines, so it never covers them. */
		.bar-reason {
			margin: 0;
			display: -webkit-box;
			-webkit-line-clamp: 2;
			line-clamp: 2;
			-webkit-box-orient: vertical;
			overflow: hidden;
		}

		.bar-reason .save-blocked {
			max-width: none;
			font-size: 12px;
			line-height: 1.3;
		}

		.action-bar :global(.btn-primary) {
			flex: 1;
			min-width: 120px;
			min-height: 44px;
			padding-inline: 10px;
			white-space: nowrap;
		}

		.action-bar .segmented {
			flex: none;
		}

		.action-bar .segmented :global(button) {
			white-space: nowrap;
			padding-inline: 10px;
		}

		.panes {
			padding-bottom: 120px;
		}

		/* Preview mode: the sheet shows its own total, so the bar keeps only the buttons. */
		.action-bar.previewing .live-total {
			display: none;
		}
	}

	/* Phones in preview mode: the sheet runs almost edge to edge. */
	@media (max-width: 639px) {
		.panes[data-pane='preview'] .preview {
			margin-inline: calc(8px - var(--page-gutter, 12px));
		}
	}

	@media (pointer: coarse) {
		.segmented button {
			min-height: 44px;
			padding-inline: 12px;
			white-space: nowrap;
		}
	}
</style>
