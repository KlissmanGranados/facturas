<script lang="ts">
	import DateField from '#lib/ui/components/DateField.svelte';
	import { RATE_AGE_TICK_MS, displayLocalTimestamp, formatRateAge, needsExchangeRate, rate as formatRate, rateDiffersFromSuggestion, rateExampleLine, rateSourceFromDisplay, exchangeRateProblem, seedBasePrices, switchAmountsIn, baseCurrencyConflict, type AmountsIn } from '#lib/domain';
	import Icon from '#lib/ui/components/Icon.svelte';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '#lib/ui/app.svelte';
	import { currencyName } from '#lib/ui/labels';
	import AmountInput from './AmountInput.svelte';
	import CurrencyAmountsFields from '../parts/CurrencyAmountsFields.svelte';
	import { currencyOptions, defaultBaseCurrency, exchangeRateFor, isLineErrorKey, sameCurrency, suggestionShown } from './rules';

	let previewRequest = 0;

	const MAX_RATE = 1_000_000_000;

	const store = app();
	const editor = $derived(store.editor);
	const invoice = $derived(editor.invoice);
	const options = $derived(currencyOptions(invoice, store.settings, currencyName));
	const received = $derived(invoice.direction === 'received');
	const baseSame = $derived(baseCurrencyConflict(invoice.amountsIn, invoice.currencyCode, invoice.rateCurrencyCode));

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

	// The message leaves the field as soon as the rate is a valid one.
	$effect(() => {
		if (editor.errors.exchangeRate && exchangeRateProblem(invoice) === null) delete editor.errors.exchangeRate;
	});

	let infoOpen = $state(false);
	let refreshing = $state(false);
	const lookupBusy = $derived(current?.state === 'loading' || refreshing);
	const differs = $derived(suggestion !== null && rateDiffersFromSuggestion(invoice.exchangeRate, suggestion.rate));
	const example = $derived(
		invoice.amountsIn === 'base' && invoice.exchangeRate > 0 ? rateExampleLine(invoice.rateCurrencyCode, invoice.currencySymbol, invoice.exchangeRate) : null
	);

	/** Sets the suggested rate back into the field (the stored source follows through the effect above). */
	function useSuggested() {
		if (suggestion) invoice.exchangeRate = suggestion.rate;
	}

	/**
	 * Asks again for the suggested rate of the current pair. The field follows the new
	 * suggestion only while it is empty or still holds the previous one; a hand-typed
	 * value stays and the "use suggested" chip offers the new rate.
	 */
	async function refreshRate() {
		const target = editor;
		if (lookupBusy || !needsExchangeRate(target.invoice)) return;
		const final = target.invoice.currencyCode;
		const base = target.invoice.rateCurrencyCode;
		const previous = suggestion?.rate ?? null;
		const mine = ++request;
		refreshing = true;
		const wasLoading = current === null || current.state === 'failed';
		if (wasLoading) lookup = { editor: target, value: { state: 'loading' } };
		try {
			const result = await store.exchangeRateService.suggest(base, final);
			if (store.editor !== target || request !== mine) return;
			if (!result.available) {
				if (wasLoading) lookup = { editor: target, value: { state: 'failed' } };
				return;
			}
			const typed = target.invoice.exchangeRate;
			if (typed === 0 || typed === previous) target.invoice.exchangeRate = exchangeRateFor(final, base, result.rate);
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
		} finally {
			refreshing = false;
		}
	}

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
	 * Switching the mode never changes what the note is worth in its own currency: converted prices become unit
	 * prices, or base prices are seeded as unit price / rate. When both currencies are the same there is no rate
	 * to seed from yet (it is 1): the default base currency brings its own, and the base prices are seeded from it.
	 */
	function setAmountsIn(next: AmountsIn) {
		const target = editor;
		if (target.invoice.amountsIn === next) return;
		const code = next === 'base' && sameCurrency(target.invoice.currencyCode, target.invoice.rateCurrencyCode) ? defaultBaseCurrency(target.invoice.currencyCode, options) : null;
		target.items = switchAmountsIn($state.snapshot(target.items), next, code ? 0 : target.invoice.exchangeRate);
		for (const key of Object.keys(target.errors)) if (isLineErrorKey(key)) delete target.errors[key];
		target.invoice.amountsIn = next;
		// A base note needs a base currency other than its own: start with a different one so no error shows up unprompted.
		if (code) void pickCurrency('rate', code, true);
	}

	/**
	 * A new currency pair takes rate 1 when both are the same; otherwise the rate is
	 * cleared and an automatic suggestion fills it unless the user types, picks another
	 * currency or leaves the editor first. A failed lookup leaves it for manual entry.
	 */
	async function pickCurrency(kind: 'currency' | 'rate', code: string, seedPrices = false) {
		const option = options.find((item) => item.code === code);
		const target = editor;
		const current = kind === 'currency' ? target.invoice.currencyCode : target.invoice.rateCurrencyCode;
		if (!option || sameCurrency(code, current)) return;
		const mine = ++request;
		if (kind === 'currency') {
			target.invoice.currencyCode = option.code;
			target.invoice.currencySymbol = option.symbol;
		} else {
			target.invoice.rateCurrencyCode = option.code;
			target.invoice.rateCurrencySymbol = option.symbol;
		}
		lookup = null;
		const final = target.invoice.currencyCode;
		const base = target.invoice.rateCurrencyCode;
		if (sameCurrency(final, base)) {
			target.invoice.exchangeRate = exchangeRateFor(final, base, null);
			target.invoice.exchangeRateSource = null;
			return;
		}
		target.invoice.exchangeRate = 0;
		target.invoice.exchangeRateSource = null;
		lookup = { editor: target, value: { state: 'loading' } };
		const result = await store.exchangeRateService.suggest(base, final);
		if (store.editor !== target || request !== mine || target.invoice.exchangeRate !== 0) return;
		if (!result.available) {
			lookup = { editor: target, value: { state: 'failed' } };
			return;
		}
		target.invoice.exchangeRate = exchangeRateFor(final, base, result.rate);
		target.invoice.exchangeRateSource = rateSourceFromDisplay(result.source);
		// The lines switched to base while there was no rate get the base prices that keep their price at this one.
		if (seedPrices && target.invoice.amountsIn === 'base') target.items = seedBasePrices($state.snapshot(target.items), target.invoice.exchangeRate);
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
	<div class="fields" class:received>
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
					aria-invalid={editor.errors.supplierReference ? 'true' : undefined}
					aria-describedby={editor.errors.supplierReference ? 'editor-supplier-ref-error' : undefined}
					oninput={() => delete editor.errors.supplierReference}
				/>
				{#if editor.errors.supplierReference}<p id="editor-supplier-ref-error" class="field-error">{editor.errors.supplierReference}</p>{/if}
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
	</div>

	<div class="amounts">
		<CurrencyAmountsFields
			id="editor"
			testid="editor-amounts-in"
			required
			stacked
			grouped
			amountsIn={invoice.amountsIn}
			{options}
			currencyCode={invoice.currencyCode}
			rateCurrencyCode={invoice.rateCurrencyCode}
			onamounts={setAmountsIn}
			onpick={(kind, code) => void pickCurrency(kind, code)}
			note={invoice.amountsIn === 'base' ? t('editor.base_note') : null}
			invalidId={baseSame ? 'editor-base-same' : undefined}
		/>
		{#if baseSame}
			<div id="editor-base-same" class="alert" role="alert" data-testid="editor-base-same">{t('editor.err_base_same')}</div>
		{/if}
	</div>

	{#if needsExchangeRate(invoice)}
		<div class="field rate">
			<label class="field-label" for="editor-rate">{t('sheet.exchange_rate')}<span class="required" aria-hidden="true">*</span></label>
			<div class="row">
				<strong>1 {invoice.rateCurrencyCode} =</strong>
				<AmountInput
					id="editor-rate"
					class="input rate-input num"
					max={MAX_RATE}
					step="0.0001"
					bind:value={invoice.exchangeRate}
					aria-invalid={editor.errors.exchangeRate ? 'true' : undefined}
					aria-describedby={editor.errors.exchangeRate ? 'editor-rate-error' : undefined}
				/>
				<strong>{invoice.currencyCode}</strong>
			</div>
			{#if editor.errors.exchangeRate}<p id="editor-rate-error" class="field-error" data-testid="editor-rate-error">{editor.errors.exchangeRate}</p>{/if}
			<div class="meta">
				{#if suggestion}
					<span class="source" data-testid="editor-rate-source">
						{suggestion.source}{#if age}{' · ' + t(age.key, age.params)}{/if}
					</span>
					{#if suggestion.stale}<span class="badge warning" data-testid="editor-rate-stale">{t('editor.rate_age_stale')}</span>{/if}
					<button type="button" class="btn-icon info" aria-expanded={infoOpen} aria-controls="editor-rate-info" aria-label={t('editor.rate_info')} title={t('editor.rate_info')} data-testid="editor-rate-info-toggle" onclick={() => (infoOpen = !infoOpen)}>
						<Icon name="info" />
					</button>
				{:else if current?.state === 'loading'}
					<span class="muted hint">{t('editor.rate_loading')}</span>
				{:else if invoice.exchangeRate > 0}
					<span class="muted hint">{t('editor.rate_hint', { code: invoice.rateCurrencyCode })}</span>
				{:else if current?.state === 'failed'}
					<span class="danger hint">{t('editor.rate_manual')}</span>
				{:else}
					<span class="danger hint">{t('editor.rate_missing')}</span>
				{/if}
				<button type="button" class="btn-icon refresh" class:spinning={lookupBusy} disabled={lookupBusy} aria-label={t('editor.rate_refresh')} title={t('editor.rate_refresh')} data-testid="editor-rate-refresh" onclick={() => void refreshRate()}>
					<Icon name="reset" />
				</button>
			</div>
			{#if suggestion && infoOpen}
				<p id="editor-rate-info" class="hint muted" data-testid="editor-rate-info">
					{t('editor.rate_source', { source: suggestion.source, time: displayLocalTimestamp(suggestion.fetchedAt) })}. {t('editor.rate_disclaimer')}
				</p>
			{/if}
			{#if suggestion && differs}
				<button type="button" class="use-suggested" data-testid="editor-rate-use-suggested" onclick={useSuggested}>
					{t('editor.rate_use_suggested', { rate: formatRate(suggestion.rate) })}
				</button>
			{/if}
			{#if example}
				<p class="hint muted" data-testid="editor-rate-example">{t('editor.rate_example', { example })}</p>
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

	/* The long "Referencia del proveedor" label wraps on phones: every label takes the same two-line room so the inputs share a baseline. */
	@media (max-width: 639px) {
		.fields.received :global(.field-label) {
			display: flex;
			align-items: flex-end;
			min-height: 3em;
		}
	}

	.amounts {
		display: flex;
		flex-direction: column;
		gap: var(--space-sm);
		margin-top: var(--space-md);
	}

	.rate {
		margin-top: var(--space-sm);
	}

	.rate :global(.rate-input) {
		width: 150px;
		max-width: min(200px, 100%);
		flex: 1 1 120px;
		min-width: 0;
		text-align: right;
	}

	/* With room, the equation "1 USDT = [____] VES" and its source line share one row. */
	@media (min-width: 640px) {
		.rate {
			display: flex;
			flex-wrap: wrap;
			align-items: center;
			column-gap: var(--space-md);
		}

		.rate > :global(.field-label),
		.rate > :global(.hint),
		.rate > :global(.use-suggested) {
			flex-basis: 100%;
		}

		.rate > .meta {
			flex: 1 1 0;
			margin-top: 0;
		}
	}

	.meta {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-xs, 6px);
		margin-top: 4px;
	}

	.source {
		font-size: 12.5px;
		color: var(--text-muted);
	}

	.meta .refresh {
		margin-left: auto;
	}

	.spinning :global(svg) {
		animation: rate-spin 0.9s linear infinite;
	}

	@keyframes rate-spin {
		to {
			transform: rotate(-360deg);
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.spinning :global(svg) {
			animation: none;
		}
	}

	.use-suggested {
		align-self: flex-start;
		min-height: 44px;
		padding: 4px 14px;
		margin-top: 4px;
		border: 1px solid var(--accent);
		border-radius: 999px;
		background: var(--accent-soft);
		color: var(--accent-hover);
		font: inherit;
		font-size: 13px;
		font-weight: 600;
		cursor: pointer;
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
