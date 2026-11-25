<script lang="ts">
	import { untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { parseInvoiceDirection, withholdingsWithUnavailableCurrency } from '#lib/domain';
	import { AppError } from '#lib/application/errors';
	import { t } from '#lib/i18n/index.svelte';
	import { app, errorText } from '#lib/ui/app.svelte';
	import { icons } from '#lib/ui/icons';
	import { listPath, paths } from '#lib/ui/paths';
	import EditorStatusBadge from '#lib/ui/components/EditorStatusBadge.svelte';
	import PageHeader from '#lib/ui/components/PageHeader.svelte';
	import ClientPicker from './invoice/ClientPicker.svelte';
	import EditorDetailsCard from './invoice/EditorDetailsCard.svelte';
	import EditorExtras from './invoice/EditorExtras.svelte';
	import EditorItemsCard from './invoice/EditorItemsCard.svelte';
	import EditorTaxesCard from './invoice/EditorTaxesCard.svelte';
	import EditorWithholdingsCard from './invoice/EditorWithholdingsCard.svelte';
	import InvoiceSheet from './invoice/InvoiceSheet.svelte';
	import { contactLine, editorDocument, numberMissing } from './invoice/rules';

	/** Below this window width the form and the preview share one pane with a toggle. */
	const TWO_PANE_MIN_WIDTH = 1210;

	const store = app();
	const editor = $derived(store.editor);
	const draft = $derived(editorDocument(editor.invoice, editor.items));
	const picked = $derived(store.client(editor.invoice.clientId));
	const contact = $derived(picked ? contactLine(picked) : '');
	const received = $derived(editor.invoice.direction === 'received');
	const title = $derived(
		editor.isEditing
			? t('editor.title_edit', { number: editor.invoice.invoiceNumber })
			: t(received ? 'editor.title_new_received' : 'editor.title_new')
	);
	const subtitle = $derived(
		t(editor.isDirty ? 'editor.subtitle_dirty' : editor.isEditing ? 'editor.subtitle_clean' : 'editor.subtitle_new')
	);

	const blockedBySubtrahend = $derived(withholdingsWithUnavailableCurrency(editor.invoice).length > 0);
	let width = $state(TWO_PANE_MIN_WIDTH);
	let saving = $state(false);
	const twoPanes = $derived(width >= TWO_PANE_MIN_WIDTH);

	// Read-only accounts cannot edit invoices.
	$effect(() => {
		if (store.signedIn && !store.canWrite) void goto(paths.home, { replaceState: true });
	});

	// A new draft follows the direction in the address (`?direction=received`), e.g. after a reload or an account switch.
	$effect(() => {
		const wanted = parseInvoiceDirection(page.url.searchParams.get('direction') ?? '');
		const current = store.editor;
		if (current.isEditing || current.isDirty || current.invoice.direction === wanted) return;
		untrack(() => store.resetEditor(wanted));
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
		if (numberMissing(target.invoice)) {
			const text = t('editor.number_required');
			target.error = text;
			store.toastError(text);
			return;
		}
		if (blockedBySubtrahend) return;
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
			if (text) {
				target.error = text;
				store.toastError(text);
			}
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

	/** Back to the invoices; the draft is dropped only once the editor was left (it may ask first). */
	async function cancel() {
		const list = listPath(editor.invoice.direction);
		await goto(list);
		if (page.url.pathname === list) store.resetEditor();
	}
</script>

<svelte:window {onkeydown} bind:innerWidth={width} />

<div class="page">
	<PageHeader {title} {subtitle}>
		{#snippet badge()}<EditorStatusBadge status={editor.status} direction={editor.invoice.direction} />{/snippet}
		{#snippet actions()}
			<button type="button" class="btn btn-primary" title={t('editor.save_shortcut')} disabled={saving || blockedBySubtrahend} onclick={save}>{t('editor.save')}</button>
			<button type="button" class="btn" onclick={cancel}>{t('action.cancel')}</button>
			{#if !twoPanes}
				<div class="segmented" role="group">
					<button type="button" aria-pressed={store.editorPane === 'edit'} onclick={() => (store.editorPane = 'edit')}>{t('editor.pane_edit')}</button>
					<button type="button" aria-pressed={store.editorPane === 'preview'} onclick={() => (store.editorPane = 'preview')}>
						{t('editor.pane_preview')}
					</button>
				</div>
			{/if}
		{/snippet}
	</PageHeader>

	{#if editor.error}
		<div class="alert" role="alert">{editor.error}</div>
	{/if}

	<div class="panes" class:two={twoPanes}>
		{#if twoPanes || store.editorPane === 'edit'}
			<div class="stack form">
				<section class="card">
					<div class="head">
						<h2 class="section-title">{received ? t('counterparty.supplier') : t('sheet.bill_to')}</h2>
						<button
							type="button"
							class="link"
							title={received ? t('editor.new_supplier_tip') : t('editor.new_client_tip')}
							onclick={() => store.openClientForm(null, true)}
						>
							{icons.add} {received ? t('editor.new_supplier') : t('clients.new')}
						</button>
					</div>
					<ClientPicker />
					{#if contact}<p class="contact muted">{contact}</p>{/if}
				</section>
				<EditorDetailsCard />
				<EditorItemsCard />
				<EditorTaxesCard />
				<EditorWithholdingsCard />
				<EditorExtras />
			</div>
		{/if}
		{#if twoPanes || store.editorPane === 'preview'}
			<div class="preview">
				<div class="row preview-head">
					<strong class="muted">{t('editor.pane_preview')}</strong>
					<span class="faint small">{t('editor.preview_hint')}</span>
				</div>
				<InvoiceSheet invoice={draft} client={picked} settings={store.settings} />
			</div>
		{/if}
	</div>
</div>

<style>
	.panes {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		gap: var(--space-lg);
		align-items: start;
	}

	.panes.two {
		grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
	}

	.form {
		min-width: 0;
	}

	.preview {
		background: var(--canvas);
		border: 1px solid var(--border);
		border-radius: var(--radius-lg);
		padding: 20px;
		min-width: 0;
	}

	.two .preview {
		position: sticky;
		top: calc(var(--nav-height) + 16px);
		max-height: calc(100vh - var(--nav-height) - 32px);
		overflow-y: auto;
	}

	.preview-head {
		margin-bottom: var(--space-sm);
	}

	.small {
		font-size: 12.5px;
	}

	.head {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: var(--space-sm);
	}

	.link {
		border: 0;
		background: none;
		padding: 0;
		font: inherit;
		color: var(--accent-hover);
		cursor: pointer;
	}

	.link:hover {
		text-decoration: underline;
	}

	.contact {
		margin: 6px 0 0;
		font-size: 12.5px;
		white-space: pre-wrap;
	}
</style>
