<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { displayLocalTimestamp, senderName, type MailSender, type RecurringInvoice, type RecurringRun } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app, pendingKey } from '../app.svelte';
	import { icons } from '../icons';
	import DataList, { type Column } from '../components/DataList.svelte';
	import EmptyState from '../components/EmptyState.svelte';
	import Modal from '../components/Modal.svelte';
	import { amountsSummary, autoSendPdfWarning, autoSendToggle, runEmailLabel, runErrorLabel, runRateLabel, scheduleSummary } from './parts/recurring';

	const store = app();
	// Mounted by the root layout only while `store.recurringPanel` is set.
	const panel = $derived(store.recurringPanel!);
	/** The client as it is now: its billing email may have changed since the dialog opened. */
	const billingEmail = $derived(store.client(panel.client.id ?? 0)?.billingEmail ?? panel.client.billingEmail);
	let senders = $state<MailSender[]>([]);

	$effect(() => {
		let current = true;
		void store.loadMailSenders().then((list) => {
			if (current && list) senders = list.senders;
		});
		return () => {
			current = false;
		};
	});
	const generated = $derived(panel.generated);
	const historyOf = $derived(panel.templates.find((item) => item.id === panel.historyFor) ?? null);

	const columns: Column<RecurringInvoice>[] = $derived([
		{ id: 'name', label: t('field.name'), cell: nameCell, primary: true },
		{ id: 'next', label: t('recurring.col_next'), cell: nextCell },
		{ id: 'active', label: t('recurring.active'), cell: activeCell },
		{ id: 'auto', label: t('recurring.auto_send'), cell: autoSendCell }
	]);

	const runColumns: Column<RecurringRun>[] = $derived([
		{ id: 'date', label: t('recurring.col_date'), cell: runDate, primary: true },
		{ id: 'status', label: t('recurring.col_status'), cell: runStatus },
		{ id: 'invoice', label: t('recurring.col_invoice'), cell: runInvoice },
		...(panel.runs.some((run) => run.rate !== null) ? [{ id: 'rate', label: t('recurring.col_rate'), cell: runRate }] : []),
		{ id: 'email', label: t('recurring.col_email'), cell: runEmail },
		{ id: 'error', label: t('recurring.col_error'), cell: runError }
	]);

	const runStatusKeys = { created: 'recurring.run_created', failed: 'recurring.run_failed', skipped: 'recurring.run_skipped' } as const;

	function close() {
		store.closeRecurring();
	}

	/** Keeps the switch in step with the server when the change fails. */
	async function toggle(event: Event & { currentTarget: HTMLInputElement }, template: RecurringInvoice, kind: 'active' | 'auto') {
		const input = event.currentTarget;
		const wanted = input.checked;
		if (kind === 'active') await store.setRecurringActive(template, wanted);
		else await store.setRecurringAutoSend(template, wanted);
		const current = store.recurringPanel?.templates.find((item) => item.id === template.id);
		input.checked = current ? (kind === 'active' ? current.active : current.autoSend) : !wanted;
	}
</script>

{#snippet nameCell(template: RecurringInvoice)}
	<div class="strong">{template.name}</div>
	{#if !template.fiscal}<span class="badge" title={t('invoice.non_fiscal_title')} data-testid="recurring-non-fiscal-badge">{t('invoice.non_fiscal')}</span>{/if}
	<div class="muted small">{scheduleSummary(template.schedule, t)}</div>
	{@const converted = amountsSummary(template, t)}
	{#if converted}<div class="muted small" data-testid="recurring-amounts-summary">{converted}</div>{/if}
	{@const via = senderName(senders, template.senderId)}
	{#if via}
		<div class="muted small" data-testid="recurring-sender-name">{t('recurring.summary_sender', { name: via })}</div>
	{/if}
	{#if template.cc.length > 0 || template.bcc.length > 0}
		<div class="muted small recipients">{t('recurring.summary_recipients', { cc: template.cc.length, bcc: template.bcc.length })}</div>
	{/if}
{/snippet}

{#snippet nextCell(template: RecurringInvoice)}
	<span class="muted small">
		{#if template.nextRunAt}{t('recurring.next_run', { date: displayLocalTimestamp(template.nextRunAt) })}{:else}{t('recurring.no_next_run')}{/if}
	</span>
	{#if template.lastRunAt}<div class="muted small">{t('recurring.last_run', { date: displayLocalTimestamp(template.lastRunAt) })}</div>{/if}
{/snippet}

{#snippet activeCell(template: RecurringInvoice)}
	<label class="checkbox" title={t('recurring.active_help')}>
		<input type="checkbox" checked={template.active} disabled={!store.canWrite || store.isPending(pendingKey.recurringActive(template.id ?? 0))} data-testid="recurring-active" onchange={(event) => toggle(event, template, 'active')} />
		{t('recurring.active')}
	</label>
{/snippet}

{#snippet autoSendCell(template: RecurringInvoice)}
	{@const state = autoSendToggle(billingEmail, template.autoSend, store.canWrite)}
	<label class="checkbox" title={state.reason ? t(state.reason) : t('recurring.auto_send_help')}>
		<input
			type="checkbox"
			checked={template.autoSend}
			disabled={state.disabled || store.isPending(pendingKey.recurringAutoSend(template.id ?? 0))}
			data-testid="recurring-auto-send"
			aria-describedby={state.reason ? 'recurring-auto-send-reason' : undefined}
			onchange={(event) => toggle(event, template, 'auto')}
		/>
		{t('recurring.auto_send')}
	</label>
	{#if state.reason}<div class="muted small" id="recurring-auto-send-reason">{t(state.reason)}</div>{/if}
	{@const pdfWarning = autoSendPdfWarning(template)}
	{#if pdfWarning}<div class="muted small" role="status" data-testid="recurring-auto-send-pdf-warning">{t(pdfWarning)}</div>{/if}
{/snippet}

{#snippet rowActions(template: RecurringInvoice)}
	<div class="row actions">
		{#if store.canWrite}
			<button type="button" class="btn btn-icon" title={t('recurring.edit')} aria-label={t('recurring.edit')} onclick={() => store.openRecurringForm(template)}><Icon name="edit" /></button>
			<button type="button" class="btn" data-testid="recurring-generate" onclick={() => store.askGenerateRecurring(template)}><Icon name="play" /> {t('recurring.generate')}</button>
		{/if}
		<button type="button" class="btn" aria-pressed={panel.historyFor === template.id} onclick={() => template.id !== null && store.toggleRecurringHistory(template.id)}>
			<Icon name="calendar" /> {panel.historyFor === template.id ? t('recurring.history_hide') : t('recurring.history')}
		</button>
		{#if store.canWrite}
			<button type="button" class="btn btn-icon danger" title={t('recurring.delete')} aria-label={t('recurring.delete')} onclick={() => store.askDeleteRecurring(template)}><Icon name="delete" /></button>
		{/if}
	</div>
{/snippet}

{#snippet runDate(run: RecurringRun)}<span class="nowrap">{displayLocalTimestamp(run.scheduledFor)}</span>{/snippet}
{#snippet runRate(run: RecurringRun)}
	{@const label = historyOf ? runRateLabel(run.rate, historyOf.template, t) : null}
	{#if label}<span class="small nowrap" data-testid="recurring-run-rate">{label}</span>{:else}<span class="muted">{icons.emptyCell}</span>{/if}
{/snippet}
{#snippet runStatus(run: RecurringRun)}<span class="badge" class:accent={run.status === 'created'}>{t(runStatusKeys[run.status])}</span>{/snippet}
{#snippet runInvoice(run: RecurringRun)}
	{#if run.invoiceId !== null}
		<button type="button" class="btn-link is-underlined" onclick={() => store.openDetail(run.invoiceId ?? 0)}>{t('recurring.open_invoice')}</button>
	{:else}<span class="muted">{icons.emptyCell}</span>{/if}
{/snippet}
{#snippet runEmail(run: RecurringRun)}<span class="muted">{runEmailLabel(run.emailStatus, t)}</span>{/snippet}
{#snippet runError(run: RecurringRun)}
	{@const reason = runErrorLabel(run.error, t)}
	{#if reason}<span class="error-text">{reason}</span>{:else}<span class="muted">{icons.emptyCell}</span>{/if}
{/snippet}

<Modal title={t('recurring.title')} width={900} onclose={close}>
	<div class="stack">
		<p class="muted subtitle">{t('recurring.subtitle', { name: panel.client.name })}</p>

		{#if store.canWrite}
			<div class="row">
				<button type="button" class="btn btn-primary" data-testid="recurring-new" onclick={() => store.openRecurringForm(null)}><Icon name="add" /> {t('recurring.new')}</button>
			</div>
		{/if}

		{#if generated}
			<div class="notice" role="status" data-testid="recurring-generated">
				{#if generated.invoiceId !== null}
					{t('recurring.generated', { number: generated.number })}
					<button type="button" class="btn-link is-underlined" onclick={() => store.openDetail(generated.invoiceId ?? 0)}>{t('recurring.open_invoice')}</button>
				{:else}
					{t('recurring.generate_none', { status: t(runStatusKeys[generated.status]) })}{#if generated.error}: {generated.error}{/if}
				{/if}
			</div>
		{/if}

		{#if panel.loading}
			<p class="muted">…</p>
		{:else if panel.templates.length === 0}
			<EmptyState icon="calendar" title={t('recurring.empty_title')} message={t('recurring.empty_message')} />
		{:else}
			<DataList rows={panel.templates} key={(template) => template.id ?? 0} {columns} actions={rowActions} />
		{/if}

		{#if historyOf}
			<section class="history" data-testid="recurring-history">
				<h3 class="section-title">{t('recurring.history')}: {historyOf.name}</h3>
				{#if panel.runsLoading && panel.runs.length === 0}
					<p class="muted">…</p>
				{:else if panel.runs.length === 0}
					<p class="muted">{t('recurring.history_empty')}</p>
				{:else}
					<DataList rows={panel.runs} key={(run) => run.id} columns={runColumns} />
				{/if}
			</section>
		{/if}
	</div>
</Modal>

<style>
	.subtitle {
		margin: 0;
	}

	.strong {
		font-weight: 600;
	}

	.small {
		font-size: 12px;
	}

	.nowrap {
		white-space: nowrap;
	}

	.actions {
		gap: 4px;
		flex-wrap: wrap;
	}

	.notice {
		padding: var(--space-sm) var(--space-md);
		border: 1px solid var(--border);
		border-radius: var(--radius-md, 8px);
		background: var(--surface-2, var(--canvas));
	}

	.error-text {
		color: var(--danger);
		font-size: 12.5px;
	}

	.history {
		border-top: 1px solid var(--border);
		padding-top: var(--space-md);
	}
</style>
