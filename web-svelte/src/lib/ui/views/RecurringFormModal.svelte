<script lang="ts">
	import { onMount, tick } from 'svelte';
	import DateField from '#lib/ui/components/DateField.svelte';
	import {
		COMMON_TIMEZONES,
		MAX_RECURRING_DAY,
		MIN_RECURRING_DAY,
		RECURRING_FREQUENCIES,
		autoSendWithoutPdf,
		baseCurrencySame,
		money,
		previewConvertedTotal,
		rate as formatRate,
		WEEKDAYS,
		clampsToMonthEnd,
		templateSenderChoice,
		recurringTemplateChoice,
		type MailTemplate,
		type MailSender,
		validateRecurring
	} from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';
	import Icon from '../components/Icon.svelte';
	import { currencyName } from '../labels';
	import Modal from '../components/Modal.svelte';
	import TextField from '../components/TextField.svelte';
	import RecipientsField from '../components/RecipientsField.svelte';
	import EditorItemsCard from './invoice/EditorItemsCard.svelte';
	import EditorTaxesCard from './invoice/EditorTaxesCard.svelte';
	import EditorWithholdingsCard from './invoice/EditorWithholdingsCard.svelte';
	import { currencyOptions, editorDocument, lineErrorKey, standingLineErrors } from './invoice/rules';
	import { focusFirstInvalid } from './parts/forms';
	import { applyTemplateEditor, weekdayLabel } from './parts/recurring';
	import CurrencyAmountsFields from './parts/CurrencyAmountsFields.svelte';

	const FORM_ID = 'recurring-form';

	const store = app();
	// Mounted by the root layout only while `store.recurringForm` is set.
	const form = store.recurringForm!;
	const editing = form.recurring.id !== null;
	const invoice = $derived(form.editor.invoice);
	const options = $derived(currencyOptions(invoice, store.settings, currencyName));
	const schedule = $derived(form.recurring.schedule);
	let busy = $state(false);
	let senders = $state<MailSender[]>([]);
	const senderOptions = $derived(templateSenderChoice(senders));
	let mailTemplates = $state<MailTemplate[]>([]);
	const templateOptions = $derived(recurringTemplateChoice(mailTemplates));

	$effect(() => {
		let current = true;
		void store.loadMailSenders().then((list) => {
			if (current && list) senders = list.senders;
		});
		void store.loadMailTemplates().then((list) => {
			if (current && list) mailTemplates = list;
		});
		return () => {
			current = false;
		};
	});

	const isBase = $derived(form.recurring.amountsIn === 'base');
	const sameBase = $derived(baseCurrencySame({ ...form.recurring, template: invoice }));

	/** Today's rate (units of the final currency per base unit) for the preview; null when unavailable. */
	let todayRate = $state<{ pair: string; value: number | null } | null>(null);
	const pair = $derived(`${invoice.rateCurrencyCode.trim().toUpperCase()}>${invoice.currencyCode.trim().toUpperCase()}`);
	const rateLoaded = $derived(todayRate !== null && todayRate.pair === pair);
	const preview = $derived(
		isBase && !sameBase && rateLoaded && todayRate?.value
			? {
					rate: todayRate.value,
					total: previewConvertedTotal(editorDocument(invoice, form.editor.items), todayRate.value)
				}
			: null
	);

	$effect(() => {
		if (!isBase || sameBase) return;
		const wanted = pair;
		const base = invoice.rateCurrencyCode;
		const final = invoice.currencyCode;
		let current = true;
		void store.exchangeRateService.suggest(base, final).then((result) => {
			if (current) todayRate = { pair: wanted, value: result.available ? result.rate : null };
		});
		return () => {
			current = false;
		};
	});

	const frequencyKeys = { weekly: 'recurring.freq_weekly', biweekly: 'recurring.freq_biweekly', monthly: 'recurring.freq_monthly' } as const;
	const capitalized = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

	function close() {
		store.recurringForm = null;
	}

	/** What the user can change, serialized: the dialog is dirty when it differs from how it opened. */
	const typed = () => JSON.stringify([$state.snapshot(form.recurring), $state.snapshot(form.editor.invoice), $state.snapshot(form.editor.items)]);
	let opened = typed();
	// The fields settle (defaults, derived values) in the first tick: that is how the dialog opened.
	onMount(() => void tick().then(() => (opened = typed())));
	/** Escape, the backdrop, the close button, Cancel and Back ask first when something was typed. */
	const requestClose = () => store.dismissForm(typed() !== opened, close);

	function pick(kind: 'currency' | 'rate', code: string) {
		const option = options.find((item) => item.code === code);
		if (!option) return;
		if (kind === 'currency') {
			invoice.currencyCode = option.code;
			invoice.currencySymbol = option.symbol;
		} else {
			invoice.rateCurrencyCode = option.code;
			invoice.rateCurrencySymbol = option.symbol;
		}
	}

	async function save(event: SubmitEvent) {
		event.preventDefault();
		const current = store.recurringForm;
		if (!current || busy) return;
		// Same rule as the note editor: a number flagged while typing (or a described line with no quantity) blocks the save.
		const errors = standingLineErrors(current.editor.errors);
		for (const item of current.editor.items) {
			if (item.description.trim() !== '' && item.quantity <= 0) errors[lineErrorKey(item, 'quantity')] = t('editor.err_quantity_positive');
		}
		current.editor.errors = errors;
		if (Object.keys(errors).length > 0) {
			current.error = null;
			await focusFirstInvalid(document.getElementById(FORM_ID));
			return;
		}
		const draft = applyTemplateEditor($state.snapshot(current.recurring), $state.snapshot(current.editor.invoice), $state.snapshot(current.editor.items));
		const problem = validateRecurring(draft);
		if (problem) {
			current.error = t(problem);
			return;
		}
		busy = true;
		try {
			current.error = null;
			await store.saveRecurring();
		} catch (error) {
			const text = store.fail(error);
			if (text && store.recurringForm) store.recurringForm.error = text;
		} finally {
			busy = false;
		}
	}
</script>

<Modal title={t(editing ? 'recurring.form_edit' : 'recurring.form_new')} width={860} onclose={requestClose}>
	<form id={FORM_ID} class="stack" novalidate onsubmit={save}>
		<p class="muted hint">{t('form.required_hint')}</p>
		<section class="card stack">
			<!-- svelte-ignore a11y_autofocus -->
			<TextField label={t('recurring.name')} bind:value={form.recurring.name} placeholder={t('recurring.name_hint')} required autofocus={!editing} />
			<div class="field">
				<label class="field-label" for="recurring-fiscal">{t('editor.fiscal_label')}</label>
				<select id="recurring-fiscal" class="select" data-testid="recurring-fiscal" value={form.recurring.fiscal ? 'fiscal' : 'non-fiscal'} onchange={(event) => (form.recurring.fiscal = event.currentTarget.value === 'fiscal')}>
					<option value="fiscal">{t('editor.fiscal_option')}</option>
					<option value="non-fiscal">{t('editor.non_fiscal_option')}</option>
				</select>
			</div>
			<div class="fields">
				<RecipientsField label={t('recipients.cc')} bind:value={form.recurring.cc} />
				<RecipientsField label={t('recipients.bcc')} bind:value={form.recurring.bcc} />
			</div>
			{#if senderOptions.visible}
				<div class="field">
					<label class="field-label" for="recurring-sender">{t('recurring.sender')}</label>
					<select id="recurring-sender" class="select" data-testid="recurring-sender" bind:value={form.recurring.senderId}>
						<option value={null}>{senderOptions.defaultName ? t('recurring.sender_default', { name: senderOptions.defaultName }) : t('recurring.sender_default_plain')}</option>
						{#each senderOptions.options as sender (sender.id)}
							<option value={sender.id}>{sender.name}</option>
						{/each}
					</select>
				</div>
			{/if}
			{#if templateOptions.visible}
				<div class="field">
					<label class="field-label" for="recurring-mail-template">{t('recurring.mail_template')}</label>
					<select id="recurring-mail-template" class="select" data-testid="recurring-mail-template" bind:value={form.recurring.mailTemplateId}>
						<option value={null}>{templateOptions.defaultName ? t('recurring.mail_template_default', { name: templateOptions.defaultName }) : t('recurring.mail_template_default_plain')}</option>
						{#each templateOptions.options as item (item.id)}
							<option value={item.id}>{item.name}</option>
						{/each}
					</select>
				</div>
			{/if}
			<div class="field">
				<label class="checkbox">
					<input type="checkbox" data-testid="recurring-attach-pdf" bind:checked={form.recurring.attachPdf} />
					{t('recurring.attach_pdf')}
				</label>
				<span class="muted small">{t('recurring.attach_pdf_help')}</span>
				{#if autoSendWithoutPdf(form.recurring)}
					<p class="muted small" role="status" data-testid="recurring-attach-pdf-warning">{t('recurring.attach_pdf_warning')}</p>
				{/if}
			</div>
			<div class="fields">
				<div class="field">
					<label class="field-label" for="recurring-frequency">{t('recurring.frequency')}</label>
					<select id="recurring-frequency" class="select" bind:value={form.recurring.schedule.frequency}>
						{#each RECURRING_FREQUENCIES as frequency (frequency)}
							<option value={frequency}>{t(frequencyKeys[frequency])}</option>
						{/each}
					</select>
				</div>
				{#if schedule.frequency === 'weekly'}
					<div class="field">
						<label class="field-label" for="recurring-weekday">{t('recurring.weekday')}<span class="required" aria-hidden="true">*</span></label>
						<select id="recurring-weekday" class="select" bind:value={form.recurring.schedule.weekday}>
							<option value={null}>{icons.emptyCell}</option>
							{#each WEEKDAYS as day (day)}
								<option value={day}>{capitalized(weekdayLabel(day, t))}</option>
							{/each}
						</select>
					</div>
				{/if}
				{#if schedule.frequency === 'monthly'}
					<div class="field">
						<label class="field-label" for="recurring-day">{t('recurring.day_of_month')}<span class="required" aria-hidden="true">*</span></label>
						<input
							id="recurring-day"
							class="input"
							type="number"
							min={MIN_RECURRING_DAY}
							max={MAX_RECURRING_DAY}
							step="1"
							aria-describedby="recurring-day-note"
							bind:value={form.recurring.schedule.dayOfMonth}
						/>
					</div>
				{/if}
				<div class="field">
					<label class="field-label" for="recurring-time">{t('recurring.time')}<span class="required" aria-hidden="true">*</span></label>
					<input id="recurring-time" class="input" type="time" bind:value={form.recurring.schedule.time} />
				</div>
				<div class="field">
					<label class="field-label" for="recurring-timezone">{t('recurring.timezone')}<span class="required" aria-hidden="true">*</span></label>
					<input id="recurring-timezone" class="input" list="recurring-timezones" bind:value={form.recurring.schedule.timezone} />
					<datalist id="recurring-timezones">
						{#each COMMON_TIMEZONES as zone (zone)}
							<option value={zone}></option>
						{/each}
					</datalist>
				</div>
				<div class="field">
					<label class="field-label" for="recurring-start">{t('recurring.start_date')}<span class="required" aria-hidden="true">*</span></label>
					<DateField id="recurring-start" bind:value={form.recurring.schedule.startDate} />
				</div>
				<div class="field">
					<label class="field-label" for="recurring-end">{t('recurring.end_date')}</label>
					<DateField
						id="recurring-end"
						value={form.recurring.schedule.endDate ?? ''}
						oninput={(iso) => (form.recurring.schedule.endDate = iso === '' ? null : iso)}
					/>
				</div>
			</div>
			{#if schedule.frequency === 'monthly'}
				<p id="recurring-day-note" class="muted hint" class:warning={clampsToMonthEnd(schedule.dayOfMonth)}>{t('recurring.day_clamp_note')}</p>
			{:else if schedule.frequency === 'biweekly'}
				<p class="muted hint">{t('recurring.biweekly_note')}</p>
			{/if}
		</section>

		<section class="card stack">
			<CurrencyAmountsFields
				id="recurring"
				testid="recurring-amounts-in"
				amountsIn={form.recurring.amountsIn}
				{options}
				currencyCode={invoice.currencyCode}
				rateCurrencyCode={invoice.rateCurrencyCode}
				onamounts={(value) => (form.recurring.amountsIn = value)}
				onpick={pick}
				note={t(isBase ? 'recurring.base_note' : 'recurring.rate_note')}
			/>
			{#if isBase}
				{#if sameBase}
					<div class="alert" role="alert" data-testid="recurring-base-same">{t('recurring.err_base_same')}</div>
				{:else if preview}
					<p class="notice" data-testid="recurring-preview">
						{t('recurring.preview', {
							total: money(preview.total, invoice.currencySymbol),
							base: invoice.rateCurrencyCode,
							rate: formatRate(preview.rate),
							final: invoice.currencySymbol.trim() || invoice.currencyCode
						})}
					</p>
				{:else}
					<p class="muted hint" data-testid="recurring-preview">{t(rateLoaded ? 'recurring.preview_none' : 'recurring.preview_loading')}</p>
				{/if}
			{/if}
		</section>

		<EditorItemsCard editor={form.editor} pricesInBase={isBase} />
		<EditorTaxesCard editor={form.editor} />
		<EditorWithholdingsCard editor={form.editor} />

		<section class="card">
			<label class="section-title" for="recurring-notes">{t('recurring.notes')}</label>
			<textarea id="recurring-notes" class="textarea" rows="3" bind:value={form.editor.invoice.notes} placeholder={t('editor.notes_hint')}></textarea>
		</section>

		{#if form.error}
			<div class="alert" role="alert">{form.error}</div>
		{/if}
	</form>

	{#snippet footer()}
		<button type="submit" form={FORM_ID} class="btn btn-primary" disabled={busy || sameBase}><Icon name="save" /> {t('recurring.save')}</button>
		<button type="button" class="btn" onclick={requestClose}>{t('action.cancel')}</button>
	{/snippet}
</Modal>

<style>
	.fields {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
		gap: var(--space-md);
	}

	.notice {
		margin: 0;
		padding: var(--space-sm) var(--space-md);
		border: 1px solid var(--border);
		border-radius: var(--radius-md, 8px);
		background: var(--surface-2, var(--canvas));
		overflow-wrap: anywhere;
	}

	.hint {
		margin: 0;
		font-size: 12.5px;
	}

	.warning {
		color: var(--warning, var(--danger));
	}
</style>
