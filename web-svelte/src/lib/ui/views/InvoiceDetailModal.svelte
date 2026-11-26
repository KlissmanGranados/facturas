<script lang="ts">
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '#lib/ui/app.svelte';
	import { icons } from '#lib/ui/icons';
	import EditorStatusBadge from '#lib/ui/components/EditorStatusBadge.svelte';
	import InvoiceStatusBadge from '#lib/ui/components/InvoiceStatusBadge.svelte';
	import InvoiceStatusMenu from '#lib/ui/components/InvoiceStatusMenu.svelte';
	import Modal from '#lib/ui/components/Modal.svelte';
	import ActionMenu from './invoice/ActionMenu.svelte';
	import BankLinksCard from './invoice/BankLinksCard.svelte';
	import InvoiceSheet from './invoice/InvoiceSheet.svelte';
	import { rowStatus } from './invoice/rules';

	/** Read-only view of a saved invoice, mounted by the root layout while `store.detail` is set. */
	const store = app();

	function close() {
		store.detail = null;
	}
</script>

{#if store.detail}
	{@const invoice = store.detail.invoice}
	{@const attachments = store.detail.attachments}
	{@const id = invoice.id}
	<Modal title={t('editor.title_edit', { number: invoice.invoiceNumber })} width={820} onclose={close}>
		{#snippet header()}
			<InvoiceStatusBadge status={invoice.status} direction={invoice.direction} />
			{#if rowStatus(invoice, store.editor) === 'unsaved'}
				<EditorStatusBadge status="unsaved" />
			{/if}
		{/snippet}

		<div class="row actions">
			<button type="button" class="btn btn-primary" onclick={() => store.downloadInvoicePdf(invoice)}>{icons.download} {t('action.download')}</button>
			{#if store.canWrite && id !== null}
				<button type="button" class="btn" onclick={() => store.editInvoice(id)}>{icons.edit} {t('action.edit')}</button>
				<ActionMenu label={t('invoice_status.change')} buttonClass="btn">
					{#snippet trigger()}{t('invoice_status.change')} ▾{/snippet}
					<InvoiceStatusMenu current={invoice.status} direction={invoice.direction} onpick={(status) => store.setInvoiceStatus(id, status)} />
				</ActionMenu>
				<button
					type="button"
					class="btn btn-icon danger"
					title={t('confirm.delete_invoice_title')}
					aria-label={t('confirm.delete_invoice_title')}
					onclick={() => store.askDeleteInvoice(id, invoice.invoiceNumber)}
				>
					{icons.delete}
				</button>
			{/if}
		</div>

		<div class="canvas">
			<InvoiceSheet {invoice} client={store.client(invoice.clientId)} settings={store.settings} />
		</div>

		{#if id !== null}
			<BankLinksCard {invoice} />
		{/if}

		{#if attachments.length > 0}
			<div class="row attachments">
				<span class="caption">{t('attachments.title').toUpperCase()}</span>
				{#each attachments as attachment (attachment.id)}
					<button type="button" class="btn-link is-underlined" title={t('attachments.open')} onclick={() => store.openAttachment(attachment)}>
						{icons.attach} {attachment.fileName}
					</button>
				{/each}
			</div>
		{/if}
	</Modal>
{/if}

<style>
	.actions {
		justify-content: flex-end;
		margin-bottom: var(--space-md);
	}

	.canvas {
		background: var(--canvas);
		border-radius: var(--radius-lg);
		padding: 16px;
		max-height: max(240px, calc(100vh - 300px));
		overflow-y: auto;
	}

	/* On phones the modal body is the only scroll container. */
	@media (max-width: 639px) {
		.canvas {
			max-height: none;
			overflow: visible;
			padding: 8px;
		}

		.actions {
			justify-content: flex-start;
		}
	}

	.attachments {
		margin-top: var(--space-md);
	}

	.caption {
		font-size: 11.5px;
		font-weight: 700;
		color: var(--text-faint);
	}

</style>
