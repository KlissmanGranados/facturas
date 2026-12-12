<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { displayLocalTimestamp, emailAction, fileSize, hasSomethingToSend, isEmailUnconfirmed, isUnsent } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app, pendingKey } from '#lib/ui/app.svelte';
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
	{@const billingEmail = store.client(invoice.clientId)?.billingEmail ?? ''}
	{@const sendable = hasSomethingToSend(invoice, attachments)}
	{@const emailing = emailAction(invoice, billingEmail, store.canWrite)}
	{@const pdfPending = id !== null && store.isPending(pendingKey.invoicePdf(id))}
	{@const statusPending = id !== null && store.isPending(pendingKey.invoiceStatus(id))}
	{@const emailPending = id !== null && store.isPending(pendingKey.invoiceEmail(id))}
	<Modal title={t(invoice.direction === 'received' ? 'editor.title_edit_received' : 'editor.title_edit', { number: invoice.invoiceNumber })} width={820} onclose={close}>
		{#snippet header()}
			<InvoiceStatusBadge status={invoice.status} direction={invoice.direction} />
			{#if invoice.direction === 'issued' && !invoice.fiscal}
				<span class="badge" title={t('invoice.non_fiscal_title')} data-testid="invoice-non-fiscal-badge">{t('invoice.non_fiscal')}</span>
			{/if}
			{#if invoice.recurringInvoiceId !== null}
				<span class="badge" title={t('recurring.badge_title')} data-testid="invoice-recurring-badge">{t('recurring.badge')}</span>
			{/if}
			{#if isUnsent(invoice)}
				<span class="badge" data-testid="invoice-unsent-badge">{t('invoice_email.unsent')}</span>
			{:else if isEmailUnconfirmed(invoice)}
				<span class="badge" title={t('invoice_email.unconfirmed_title')} data-testid="invoice-unconfirmed-badge">{t('invoice_email.unconfirmed')}</span>
			{/if}
			{#if rowStatus(invoice, store.editor) === 'unsaved'}
				<EditorStatusBadge status="unsaved" />
			{/if}
		{/snippet}

		<div class="row actions">
			<button
				type="button"
				class="btn btn-primary"
				disabled={pdfPending}
				aria-busy={pdfPending}
				onclick={() => store.downloadInvoicePdf(invoice)}><Icon name="download" /> {t('action.download')}</button>
			{#if store.canWrite && id !== null}
				<button type="button" class="btn" onclick={() => store.editInvoice(id)}><Icon name="edit" /> {t('action.edit')}</button>
				<ActionMenu label={t('invoice_status.change')} buttonClass="btn" busy={statusPending}>
					{#snippet trigger()}{t('invoice_status.change')} <Icon name="chevronDown" size="0.9em" />{/snippet}
					<InvoiceStatusMenu current={invoice.status} direction={invoice.direction} onpick={(status) => store.setInvoiceStatus(id, status)} />
				</ActionMenu>
				<button
					type="button"
					class="btn btn-icon danger"
					title={t('confirm.delete_invoice_title')}
					aria-label={t('confirm.delete_invoice_title')}
					onclick={() => store.askDeleteInvoice(id, invoice.invoiceNumber)}
				>
					<Icon name="delete" />
				</button>
			{/if}
		</div>

		{#if emailing === 'sent'}
			<p class="email-note" data-testid="invoice-emailed">
				{t(invoice.email.emailedVia ? 'invoice_email.sent_via' : 'invoice_email.sent', {
					date: displayLocalTimestamp(invoice.email.sentAt ?? ''),
					email: invoice.email.sentTo ?? '',
					via: invoice.email.emailedVia ?? ''
				})}
				{#if invoice.email.emailedTemplate}{t('invoice_email.sent_template', { name: invoice.email.emailedTemplate })}{/if}
				{#if invoice.email.mode === 'automatic'}({t('invoice_email.automatic')}){/if}
			</p>
		{:else if emailing === 'no_billing_email'}
			<p class="email-note" data-testid="invoice-email-missing">{t('invoice_email.no_billing_email')}</p>
		{/if}
		{#if isEmailUnconfirmed(invoice)}
			<p class="email-note email-warning" role="alert" data-testid="invoice-email-unconfirmed">{t('invoice_email.unconfirmed_note')}</p>
		{/if}
		{#if emailing === 'ready' || emailing === 'no_billing_email' || emailing === 'unconfirmed'}
			<div class="row email-actions">
				<button
					type="button"
					class="btn"
					data-testid="invoice-send-email"
					disabled={emailing === 'no_billing_email' || !sendable || emailPending}
					aria-busy={emailPending}
					title={emailing === 'no_billing_email' ? t('invoice_email.no_billing_email') : !sendable ? t('invoice_email.nothing_to_send_hint') : undefined}
					onclick={() => store.askSendInvoiceEmail(invoice, billingEmail, attachments)}
				>
					{emailing === 'unconfirmed' ? t('invoice_email.resend') : invoice.email.error ? t('invoice_email.retry') : t('invoice_email.send')}
				</button>
			</div>
			<p class="email-note" data-testid="invoice-pdf-state">{t(invoice.attachPdf ? 'invoice_email.pdf_included' : 'invoice_email.pdf_excluded')}</p>
			{#if !sendable && (emailing === 'ready' || emailing === 'unconfirmed')}
				<p class="email-note email-error" data-testid="invoice-nothing-to-send">{t('invoice_email.nothing_to_send_hint')}</p>
			{/if}
			{#if invoice.email.error && emailing !== 'unconfirmed'}
				<p class="email-note email-error" role="alert" data-testid="invoice-email-error">{t('invoice_email.failed', { error: invoice.email.error })}</p>
			{/if}
		{/if}

		<div class="canvas">
			<InvoiceSheet {invoice} client={store.client(invoice.clientId)} settings={store.settings} />
		</div>

		{#if id !== null}
			<BankLinksCard {invoice} />
		{/if}

		{#if attachments.length > 0}
			<div class="attachments">
				<span class="caption">{t('attachments.title').toUpperCase()}</span>
				<ul>
					{#each attachments as attachment (attachment.id)}
						<li>
							<button
								type="button"
								class="btn-link is-underlined file-link"
								title={t('attachments.open')}
								disabled={store.isPending(pendingKey.attachmentOpen(attachment.id))}
								aria-busy={store.isPending(pendingKey.attachmentOpen(attachment.id))}
								onclick={() => store.openAttachment(attachment)}>
								<Icon name="attach" /> {attachment.fileName}
							</button>
							<span class="muted small nowrap">{fileSize(attachment.sizeBytes, store.locale)}</span>
							{#if invoice.direction === 'issued'}
								<label class="send-flag">
									<input
										type="checkbox"
										data-testid="attachment-send-by-email"
										checked={attachment.sendByEmail}
										disabled={!store.canWrite || store.isPending(pendingKey.attachmentSend(attachment.id))}
										onchange={(event) => store.setAttachmentSendByEmail(attachment, event.currentTarget.checked)}
									/>
									{t('attachments.send_by_email')}
								</label>
							{/if}
						</li>
					{/each}
				</ul>
			</div>
		{/if}
	</Modal>
{/if}

<style>
	.actions {
		justify-content: flex-end;
		margin-bottom: var(--space-md);
	}

	.email-actions {
		justify-content: flex-end;
		margin-bottom: var(--space-sm, 8px);
	}

	.email-note {
		margin: 0 0 var(--space-sm, 8px);
		font-size: 13px;
		color: var(--text-muted);
	}

	/* A warning, not an error: it carries its own border and the word "warning" in its text, so it never relies on color alone. */
	.email-warning {
		padding: 6px 10px;
		border: 1px solid var(--warning, #b7791f);
		border-left-width: 4px;
		border-radius: var(--radius-sm, 6px);
		color: var(--text);
	}

	.email-error {
		color: var(--danger, #c0392b);
	}

	.canvas {
		background: var(--canvas);
		border-radius: var(--radius-lg);
		padding: 16px;
	}

	/* The modal body is the only scroll container: the preview grows to its content inside it. */
	@media (max-width: 639px) {
		.canvas {
			padding: 8px;
		}

		.actions {
			justify-content: flex-start;
		}

		/* Delete sits at the far end of the row, apart from the status button it used to touch. */
		.actions .danger {
			margin-inline-start: auto;
		}
	}

	.attachments {
		margin-top: var(--space-md);
	}

	.attachments ul {
		list-style: none;
		margin: 4px 0 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}

	.attachments li {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-sm);
		min-width: 0;
	}

	.file-link {
		text-align: left;
		overflow-wrap: anywhere;
		min-width: 0;
	}

	.send-flag {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		font-size: 13px;
		margin-left: auto;
	}

	@media (max-width: 899px) {
		.send-flag {
			min-height: 44px;
			padding-inline: 4px;
		}
	}

	.caption {
		font-size: 11.5px;
		font-weight: 700;
		color: var(--text-muted);
	}

</style>
