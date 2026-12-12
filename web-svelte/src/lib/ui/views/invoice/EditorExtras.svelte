<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { t } from '#lib/i18n/index.svelte';
	import { app, pendingKey } from '#lib/ui/app.svelte';
	import EditorSection from './EditorSection.svelte';
	import { addPendingFiles, attachmentsSummary, notesSummary } from './rules';

	/** Notes and attachments of the draft; new files upload and removals apply on save. */
	const store = app();
	const editor = $derived(store.editor);
	let picker: HTMLInputElement | undefined = $state();

	const fileCount = $derived(editor.attachments.length + editor.pendingFiles.length);
	const pdfFlag = $derived(editor.invoice.direction === 'issued' && editor.invoice.attachPdf);

	function attach(event: Event & { currentTarget: HTMLInputElement }) {
		const input = event.currentTarget;
		const files = [...(input.files ?? [])];
		input.value = '';
		if (files.length === 0) return;
		editor.pendingFiles = addPendingFiles(editor.pendingFiles, files);
		store.toastOk(t('toast.files_attached', { count: files.length }));
	}

	function removeStored(index: number) {
		const [attachment] = editor.attachments.splice(index, 1);
		if (attachment) editor.removedAttachments.push(attachment);
	}

	function removePending(index: number) {
		editor.pendingFiles.splice(index, 1);
	}
</script>

<div class="extras">
	<EditorSection id="editor-notes-section" title={t('sheet.notes')} summary={notesSummary(editor.invoice.notes, t('editor.summary_notes_none'))} collapsible hasContent={editor.invoice.notes.trim() !== ''}>
		<textarea id="editor-notes" class="textarea" rows="5" aria-labelledby="editor-notes-section-title" bind:value={editor.invoice.notes} placeholder={t('editor.notes_hint')}></textarea>
	</EditorSection>

	<EditorSection
		id="editor-attachments"
		title={t('attachments.title')}
		summary={attachmentsSummary(fileCount, pdfFlag, t)}
		collapsible
		hasContent={fileCount > 0}
	>
		{#snippet actions()}
			<button type="button" class="btn" onclick={() => picker?.click()}><Icon name="attach" /> {t('attachments.add')}</button>
		{/snippet}
		<input bind:this={picker} type="file" multiple hidden onchange={attach} />
		{#if editor.attachments.length === 0 && editor.pendingFiles.length === 0}
			<p class="muted">{t('attachments.empty')}</p>
		{/if}
		{#if editor.invoice.direction === 'issued' && editor.pendingFiles.length > 0}
			<p class="muted small">{t('attachments.send_by_email_after_save')}</p>
		{/if}
		{#if editor.invoice.direction === 'issued'}
			<label class="send-flag">
				<input type="checkbox" data-testid="invoice-attach-pdf" bind:checked={editor.invoice.attachPdf} disabled={!store.canWrite} />
				{t('editor.attach_pdf')}
			</label>
		{/if}
		<ul>
			{#each editor.attachments as attachment, i (attachment.id)}
				<li>
					<button
						type="button"
						class="btn-link file-link"
						title={t('attachments.open')}
						disabled={store.isPending(pendingKey.attachmentOpen(attachment.id))}
						aria-busy={store.isPending(pendingKey.attachmentOpen(attachment.id))}
						onclick={() => store.openAttachment(attachment)}
					>
						<Icon name="document" /> {attachment.fileName}
					</button>
					{#if editor.invoice.direction === 'issued'}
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
					<button type="button" class="btn btn-icon danger" title={t('attachments.remove')} aria-label={t('attachments.remove')} onclick={() => removeStored(i)}>
						<Icon name="delete" />
					</button>
				</li>
			{/each}
			{#each editor.pendingFiles as file, i (i)}
				<li>
					<span class="name">
						<button type="button" class="btn-link file-link" title={t('attachments.open')} onclick={() => store.documents.openFile(file.name, file)}>
							<Icon name="document" /> {file.name}
						</button>
						<span class="badge success">{t('attachments.new')}</span>
					</span>
					<button type="button" class="btn btn-icon danger" title={t('attachments.remove')} aria-label={t('attachments.remove')} onclick={() => removePending(i)}>
						<Icon name="delete" />
					</button>
				</li>
			{/each}
		</ul>
	</EditorSection>
</div>

<style>
	.extras {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(300px, 100%), 1fr));
		gap: var(--space-md);
	}

	p {
		margin: 0;
	}

	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}

	li {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-sm);
		min-width: 0;
	}

	.name {
		display: flex;
		align-items: center;
		gap: var(--space-sm);
		min-width: 0;
	}

	.send-flag {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		font-size: 13px;
		white-space: nowrap;
		margin-left: auto;
	}

	@media (max-width: 899px) {
		.send-flag {
			min-height: 44px;
		}
	}

	.file-link {
		text-align: left;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		min-width: 0;
	}
</style>
