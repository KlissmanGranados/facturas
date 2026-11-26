<script lang="ts">
	import {
		COMMON_TIMEZONES,
		MAX_RECURRING_DAY,
		MIN_RECURRING_DAY,
		RECURRING_FREQUENCIES,
		WEEKDAYS,
		clampsToMonthEnd,
		templateSenderChoice,
		type MailSender,
		validateRecurring
	} from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';
	import { currencyName } from '../labels';
	import Modal from '../components/Modal.svelte';
	import TextField from '../components/TextField.svelte';
	import RecipientsField from '../components/RecipientsField.svelte';
	import EditorItemsCard from './invoice/EditorItemsCard.svelte';
	import EditorTaxesCard from './invoice/EditorTaxesCard.svelte';
	import EditorWithholdingsCard from './invoice/EditorWithholdingsCard.svelte';
	import { currencyOptions, sameCurrency } from './invoice/rules';
	import { applyTemplateEditor, weekdayLabel } from './parts/recurring';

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

	$effect(() => {
		let current = true;
		void store.loadMailSenders().then((list) => {
			if (current && list) senders = list.senders;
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

<Modal title={t(editing ? 'recurring.form_edit' : 'recurring.form_new')} width={860} onclose={close}>
	<form id={FORM_ID} class="stack" novalidate onsubmit={save}>
		<p class="muted hint">{t('form.required_hint')}</p>
		<section class="card stack">
			<!-- svelte-ignore a11y_autofocus -->
			<TextField label={t('recurring.name')} bind:value={form.recurring.name} placeholder={t('recurring.name_hint')} required autofocus={!editing} />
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
					<input id="recurring-start" class="input" type="date" title={t('date.hint')} bind:value={form.recurring.schedule.startDate} />
				</div>
				<div class="field">
					<label class="field-label" for="recurring-end">{t('recurring.end_date')}</label>
					<input
						id="recurring-end"
						class="input"
						type="date"
						title={t('date.hint')}
						value={form.recurring.schedule.endDate ?? ''}
						oninput={(event) => (form.recurring.schedule.endDate = event.currentTarget.value === '' ? null : event.currentTarget.value)}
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
			<div class="fields">
				<div class="field">
					<label class="field-label" for="recurring-currency">{t('recurring.currency')}</label>
					<select
						id="recurring-currency"
						class="select"
						value={options.find((option) => sameCurrency(option.code, invoice.currencyCode))?.code}
						onchange={(event) => pick('currency', event.currentTarget.value)}
					>
						{#each options as option (option.code)}
							<option value={option.code}>{option.symbol}  {option.code} — {option.name}</option>
						{/each}
					</select>
				</div>
				<div class="field">
					<label class="field-label" for="recurring-rate-currency">{t('recurring.rate_currency')}</label>
					<select
						id="recurring-rate-currency"
						class="select"
						value={options.find((option) => sameCurrency(option.code, invoice.rateCurrencyCode))?.code}
						onchange={(event) => pick('rate', event.currentTarget.value)}
					>
						{#each options as option (option.code)}
							<option value={option.code}>{option.symbol}  {option.code} — {option.name}</option>
						{/each}
					</select>
				</div>
			</div>
			<p class="muted hint">{t('recurring.rate_note')}</p>
		</section>

		<EditorItemsCard editor={form.editor} />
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
		<button type="submit" form={FORM_ID} class="btn btn-primary" disabled={busy}>{icons.save} {t('recurring.save')}</button>
		<button type="button" class="btn" onclick={close}>{t('action.cancel')}</button>
	{/snippet}
</Modal>

<style>
	.fields {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
		gap: var(--space-md);
	}

	.hint {
		margin: 0;
		font-size: 12.5px;
	}

	.warning {
		color: var(--warning, var(--danger));
	}
</style>
