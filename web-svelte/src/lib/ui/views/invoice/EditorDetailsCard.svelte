<script lang="ts">
	import DateField from '#lib/ui/components/DateField.svelte';
	import { RATE_AGE_TICK_MS, displayLocalTimestamp, formatRateAge, needsExchangeRate, rateSourceFromDisplay } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '#lib/ui/app.svelte';
	import { currencyName } from '#lib/ui/labels';
	import AmountInput from './AmountInput.svelte';
	import { currencyOptions, exchangeRateFor, sameCurrency, suggestionShown } from './rules';

	let previewRequest = 0;

	const MAX_RATE = 1_000_000_000;

	const store = app();
	const editor = $derived(store.editor);
	const invoice = $derived(editor.invoice);
	const options = $derived(currencyOptions(invoice, store.settings, currencyName));
	const received = $derived(invoice.direction === 'received');

	type Lookup =
		| { state: 'loading' }
		| { state: 'failed' }
		| {
				state: 'done';
				rate: number;
				source: string;
				fetchedAt: string;
				ageSeconds: number | null;
				stale: boolean;
				receivedAt: number;
		  };
	let lookup = $state<{ editor: unknown; value: Lookup } | null>(null);
	let request = 0;
	const current = $derived(lookup && lookup.editor === editor ? lookup.value : null);
	const suggestion = $derived(current?.state === 'done' ? current : null);

	/** Age = server age at receipt + time elapsed since; the client clock is never compared with fetchedAt. */
	let now = $state(performance.now());
	const age = $derived(
		suggestion && suggestion.ageSeconds !== null ? formatRateAge(suggestion.ageSeconds + Math.max(0, now - suggestion.receivedAt) / 1000) : null
	);

	$effect(() => {
		if (!suggestion || suggestion.ageSeconds === null) return;
		now = performance.now();
		const timer = setInterval(() => (now = performance.now()), RATE_AGE_TICK_MS);
		return () => clearInterval(timer);
	});

	/** While a suggestion is live, the stored source follows whether the field still holds the suggested rate. */
	$effect(() => {
		if (!suggestion) return;
		const wanted = suggestionShown(invoice.exchangeRate, suggestion) ? rateSourceFromDisplay(suggestion.source) : null;
		if (invoice.exchangeRateSource !== wanted) invoice.exchangeRateSource = wanted;
	});

	/**
	 * Switches the sequence of a new collection note and shows that sequence's next
	 * number as a preview (the server assigns the final one on save).
	 */
	async function pickFiscal(fiscal: boolean) {
		const target = editor;
		if (target.isEditing || target.invoice.fiscal === fiscal) return;
		const mine = ++previewRequest;
		target.invoice.fiscal = fiscal;
		target.invoice.invoiceNumber = fiscal ? store.nextNumber : store.nextNonFiscalNumber;
		const account = store.account;
		if (!account) return;
		try {
			const next = await store.invoiceService.nextInvoiceNumber(account, fiscal);
			if (store.editor === target && previewRequest === mine) target.invoice.invoiceNumber = next;
		} catch {
			// The preview is informational: keep the last known one.
		}
	}

	/**
	 * A new currency takes rate 1 when it is the reference one; otherwise the rate is
	 * cleared and an automatic suggestion fills it unless the user types, picks another
	 * currency or leaves the editor first. A failed lookup leaves it for manual entry.
	 */
	async function pickCurrency(code: string) {
		const option = options.find((item) => item.code === code);
		const target = editor;
		if (!option || sameCurrency(code, target.invoice.currencyCode)) return;
		const base = target.invoice.rateCurrencyCode;
		const mine = ++request;
		target.invoice.currencyCode = option.code;
		target.invoice.currencySymbol = option.symbol;
		lookup = null;
		if (sameCurrency(code, base)) {
			target.invoice.exchangeRate = exchangeRateFor(code, base, null);
			target.invoice.exchangeRateSource = null;
			return;
		}
		target.invoice.exchangeRate = 0;
		target.invoice.exchangeRateSource = null;
		lookup = { editor: target, value: { state: 'loading' } };
		const result = await store.exchangeRateService.suggest(base, option.code);
		if (store.editor !== target || request !== mine || target.invoice.exchangeRate !== 0) return;
		if (!result.available) {
			lookup = { editor: target, value: { state: 'failed' } };
			return;
		}
		target.invoice.exchangeRate = exchangeRateFor(code, base, result.rate);
		target.invoice.exchangeRateSource = rateSourceFromDisplay(result.source);
		lookup = {
			editor: target,
			value: {
				state: 'done',
				rate: result.rate,
				source: result.source,
				fetchedAt: result.fetchedAt,
				ageSeconds: result.ageSeconds ?? null,
				stale: result.stale === true,
				receivedAt: performance.now()
			}
		};
	}
</script>

<section class="card">
	<h2 class="section-title">{t('editor.details')}</h2>
	<div class="fields">
		<div class="field">
			<label class="field-label" for="editor-number">{t('field.invoice_number')}</label>
			<input id="editor-number" class="input" value={invoice.invoiceNumber} readonly aria-readonly="true" />
			{#if !editor.isEditing}
				<p class="hint muted" data-testid="editor-number-hint">{t('editor.number_assigned_hint')}</p>
			{/if}
		</div>
		{#if received}
			<div class="field">
				<label class="field-label" for="editor-supplier-ref">{t('field.supplier_reference')}<span class="required" aria-hidden="true">*</span></label>
				<input
					id="editor-supplier-ref"
					class="input"
					bind:value={invoice.supplierReference}
					title={t('editor.supplier_reference_hint')}
					required
				/>
			</div>
		{/if}
		{#if !received}
			<div class="field">
				<label class="field-label" for="editor-fiscal">{t('editor.fiscal_label')}</label>
				{#if editor.isEditing}
					<input id="editor-fiscal" class="input" value={invoice.fiscal ? t('editor.fiscal_option') : t('editor.non_fiscal_option')} readonly aria-readonly="true" title={t('editor.fiscal_fixed_hint')} />
				{:else}
					<select id="editor-fiscal" class="select" value={invoice.fiscal ? 'fiscal' : 'non-fiscal'} onchange={(event) => void pickFiscal(event.currentTarget.value === 'fiscal')}>
						<option value="fiscal">{t('editor.fiscal_option')}</option>
						<option value="non-fiscal">{t('editor.non_fiscal_option')}</option>
					</select>
				{/if}
			</div>
		{/if}
		<div class="field">
			<label class="field-label" for="editor-date">{t('sheet.issue_date')}<span class="required" aria-hidden="true">*</span></label>
			<DateField id="editor-date" bind:value={invoice.date} required />
		</div>
		<div class="field currency">
			<label class="field-label" for="editor-currency">{t('sheet.currency')}<span class="required" aria-hidden="true">*</span></label>
			<select
				id="editor-currency"
				class="select"
				value={options.find((option) => sameCurrency(option.code, invoice.currencyCode))?.code}
				onchange={(event) => {
					const select = event.currentTarget;
					const code = select.value;
					select.value = options.find((option) => sameCurrency(option.code, invoice.currencyCode))?.code ?? code;
					void pickCurrency(code);
				}}
			>
				{#each options as option (option.code)}
					<option value={option.code}>
						{option.symbol}  {option.code} — {option.name}{option.reference ? ` · ${t('editor.rate_reference')}` : ''}
					</option>
				{/each}
			</select>
		</div>
	</div>

	{#if needsExchangeRate(invoice)}
		<div class="field rate">
			<label class="field-label" for="editor-rate">{t('sheet.exchange_rate')}<span class="required" aria-hidden="true">*</span></label>
			<div class="row">
				<strong>1 {invoice.rateCurrencyCode} =</strong>
				<AmountInput id="editor-rate" class="input rate-input num" max={MAX_RATE} step="0.0001" bind:value={invoice.exchangeRate} />
				<strong>{invoice.currencyCode}</strong>
			</div>
			{#if suggestion && suggestionShown(invoice.exchangeRate, suggestion)}
				<p class="hint muted">{t('editor.rate_source', { source: suggestion.source, time: displayLocalTimestamp(suggestion.fetchedAt) })}</p>
				{#if age}
					<p class="hint" class:warning={suggestion.stale} class:muted={!suggestion.stale}>
						{t(age.key, age.params)}{#if suggestion.stale}. {t('editor.rate_age_stale')}{/if}
					</p>
				{:else if suggestion.stale}
					<p class="hint warning">{t('editor.rate_age_stale')}</p>
				{/if}
				<p class="hint muted">{t('editor.rate_disclaimer')}</p>
			{:else if current?.state === 'loading'}
				<p class="hint muted">{t('editor.rate_loading')}</p>
			{:else if invoice.exchangeRate > 0}
				<p class="hint muted">{t('editor.rate_hint', { code: invoice.rateCurrencyCode })}</p>
			{:else if current?.state === 'failed'}
				<p class="hint danger">{t('editor.rate_manual')}</p>
			{:else}
				<p class="hint danger">{t('editor.rate_missing')}</p>
			{/if}
		</div>
	{/if}
</section>

<style>
	.fields {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
		gap: var(--space-md);
	}

	.currency {
		grid-column: 1 / -1;
	}

	.rate {
		margin-top: var(--space-sm);
	}

	.rate :global(.rate-input) {
		width: 150px;
		max-width: 100%;
		flex: 1 1 120px;
		min-width: 0;
	}

	.hint {
		margin: 0;
		font-size: 12.5px;
	}

	.warning {
		color: var(--warning, var(--danger));
	}

	.danger {
		color: var(--danger);
	}
</style>
