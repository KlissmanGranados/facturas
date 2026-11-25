<script lang="ts">
	import { needsExchangeRate } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '#lib/ui/app.svelte';
	import { icons } from '#lib/ui/icons';
	import { currencyName } from '#lib/ui/labels';
	import AmountInput from './AmountInput.svelte';
	import { currencyOptions, exchangeRateFor, sameCurrency } from './rules';

	const NUMBER_HINT = '000001';
	const MAX_RATE = 1_000_000_000;

	const store = app();
	const editor = $derived(store.editor);
	const invoice = $derived(editor.invoice);
	const options = $derived(currencyOptions(invoice, store.settings, currencyName));
	const received = $derived(invoice.direction === 'received');
	/** Received numbers are typed by the user: nothing is suggested. */
	const canReset = $derived(!received && !editor.isEditing && invoice.invoiceNumber !== editor.suggestedNumber);

	/** A new currency takes rate 1 when it is the reference one, else the last rate used for it. */
	async function pickCurrency(code: string) {
		const option = options.find((item) => item.code === code);
		const target = editor;
		if (!option || sameCurrency(code, target.invoice.currencyCode)) return;
		const base = target.invoice.rateCurrencyCode;
		const account = store.account;
		let last: number | null | undefined = null;
		if (!sameCurrency(code, base) && account) last = await store.take(store.invoiceService.lastExchangeRate(account, code, base, target.invoice.direction));
		if (store.editor !== target) return;
		target.invoice.exchangeRate = exchangeRateFor(code, base, last);
		target.invoice.currencyCode = option.code;
		target.invoice.currencySymbol = option.symbol;
	}
</script>

<section class="card">
	<h2 class="section-title">{t('editor.details')}</h2>
	<div class="fields">
		<div class="field">
			<label class="field-label" for="editor-number">{t('field.invoice_number')}<span class="required" aria-hidden="true">*</span></label>
			<div class="row number">
				<input
					id="editor-number"
					class="input"
					bind:value={invoice.invoiceNumber}
					placeholder={received ? '' : NUMBER_HINT}
					title={received ? t('editor.number_supplier_hint') : undefined}
					required
				/>
				{#if !received}
					<button
						type="button"
						class="btn btn-icon reset"
						disabled={!canReset}
						title={t('editor.use_suggested', { number: editor.suggestedNumber })}
						aria-label={t('editor.use_suggested', { number: editor.suggestedNumber })}
						onclick={() => (invoice.invoiceNumber = editor.suggestedNumber)}
					>
						{icons.reset}
					</button>
				{/if}
			</div>
		</div>
		<div class="field">
			<label class="field-label" for="editor-date">{t('sheet.issue_date')}<span class="required" aria-hidden="true">*</span></label>
			<input id="editor-date" class="input" type="date" title={t('date.hint')} bind:value={invoice.date} required />
		</div>
		<div class="field">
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
			{#if invoice.exchangeRate > 0}
				<p class="hint muted">{t('editor.rate_hint', { code: invoice.rateCurrencyCode })}</p>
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

	.number {
		flex-wrap: nowrap;
		gap: 4px;
	}

	.reset {
		flex: none;
		border-color: var(--border);
	}

	.rate {
		margin-top: var(--space-sm);
	}

	.rate :global(.rate-input) {
		width: 150px;
	}

	.hint {
		margin: 0;
		font-size: 12.5px;
	}

	.danger {
		color: var(--danger);
	}
</style>
