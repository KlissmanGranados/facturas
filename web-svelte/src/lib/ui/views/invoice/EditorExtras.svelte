<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '#lib/ui/app.svelte';
	import { addPendingFiles } from './rules';

	/** Notes and attachments of the draft; new files upload and removals apply on save. */
	const store = app();
	const editor = $derived(store.editor);
	let picker: HTMLInputElement | undefined = $state();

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
	<section class="card">
		<label class="section-title" for="editor-notes">{t('sheet.notes')}</label>
		<textarea id="editor-notes" class="textarea" rows="5" bind:value={editor.invoice.notes} placeholder={t('editor.notes_hint')}></textarea>
	</section>

	<section class="card">
		<div class="head">
			<h2 class="section-title">{t('attachments.title')}</h2>
			<button type="button" class="btn" onclick={() => picker?.click()}><Icon name="attach" /> {t('attachments.add')}</button>
			<input bind:this={picker} type="file" multiple hidden onchange={attach} />
		</div>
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
					<button type="button" class="btn-link file-link" title={t('attachments.open')} onclick={() => store.openAttachment(attachment)}>
						<Icon name="document" /> {attachment.fileName}
					</button>
					{#if editor.invoice.direction === 'issued'}
						<label class="send-flag">
							<input
								type="checkbox"
								data-testid="attachment-send-by-email"
								checked={attachment.sendByEmail}
								disabled={!store.canWrite}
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
	</section>
</div>

<style>
	.extras {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(300px, 100%), 1fr));
		gap: var(--space-md);
	}

	.section-title {
		display: block;
	}

	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-sm);
		margin-bottom: var(--space-sm);
	}

	.head .section-title {
		margin: 0;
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
