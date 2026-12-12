<script lang="ts">
	import { money, percent, subtotal, taxAmountsByKey, taxesTotal, toInvoiceWithholding, hasSubtrahend, withholdingApplicable, withholdingsWithUnavailableCurrency, subtrahendConvertible, withholdingAmount, displayDate, parseDate, type Withholding } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '#lib/ui/app.svelte';
	import type { EditorState } from '#lib/ui/editor.svelte';
	import { paths } from '#lib/ui/paths';
	import EditorSection from './EditorSection.svelte';
	import { appliedSummary, baseTaxName, editorDocument, subtrahendAlertVisible, taxUnitFormula, toggleWithholding, withholdingBlockedReason, withholdingChoices } from './rules';
	import { applyTaxUnit, needsTaxUnit, TaxUnitResolver } from './tax-unit-preview';

	/** The editor to bind to; the invoice editor when omitted (the recurring template form passes its own). */
	/**
	 * `collapsible` folds the card on phones (the invoice editor); the recurring form keeps it always open.
	 * `attempted` is a save the editor refused: a blocking alert in the card then opens it.
	 */
	let { editor: given, collapsible = false, attempted = false }: { editor?: EditorState; collapsible?: boolean; attempted?: boolean } = $props();

	const store = app();
	const editor = $derived(given ?? store.editor);
	const symbol = $derived(editor.invoice.currencySymbol);
	const draft = $derived(editorDocument(editor.invoice, editor.items));
	const base = $derived(subtotal(draft));
	const taxesBase = $derived(taxesTotal(draft));
	const lines = $derived(taxAmountsByKey(editor.invoice.taxes, base, draft.amountsVersion));
	const choices = $derived(withholdingChoices(store.withholdings, editor.invoice.withholdings));
	const alertsShown = $derived(attempted || subtrahendAlertVisible(editor.items, editor.invoice.currencyCode, editor.initialCurrencyCode));
	const empty = $derived(choices.catalog.length === 0 && editor.invoice.withholdings.length === 0);

	const blocked = $derived(withholdingsWithUnavailableCurrency(editor.invoice).length > 0);
	const summary = $derived(
		appliedSummary(
			editor.invoice.withholdings.map((item) => item.name),
			{ none: 'editor.summary_withholdings_none', one: 'editor.summary_withholdings_one', many: 'editor.summary_withholdings_many' },
			t
		)
	);

	// The U.T. of the issue date, for the preview of a subtrahend from the U.T.: cached per date. The
	// recurring template form (a given editor) has no issue date: the server resolves it on each run.
	const resolver = new TaxUnitResolver((date) => store.taxUnitService.taxUnitOn(date));
	/** The issue date with no U.T. (422 `tax_unit.unavailable`); empty when there is none missing. */
	let missingOn = $state('');

	/** Bumped by "Retry lookup" so the effect below asks again for the date that failed. */
	let attempt = $state(0);
	/** The date whose lookup failed, shown in the alert; empty when none failed. */
	let failedOn = $state('');

	$effect(() => {
		void attempt;
		const date = editor.invoice.date;
		const list = editor.invoice.withholdings;
		const target = editor;
		// A loaded document keeps the U.T. the server stored while its date is unchanged.
		const keep = editor.isEditing && date === editor.initialDate;
		if (given || !needsTaxUnit(list, keep) || parseDate(date) === null) {
			missingOn = '';
			failedOn = '';
			if (!given) target.taxUnit = 'idle';
			return;
		}
		let stale = false;
		target.taxUnit = 'pending';
		failedOn = '';
		void resolver.resolve(date).then((result) => {
			if (stale) return;
			if (result.status === 'failed') {
				// Not final: the preview leaves the subtrahend out until the lookup answers; saving waits for it (see `saveEditor`).
				target.taxUnit = 'failed';
				failedOn = date;
				return;
			}
			target.taxUnit = 'idle';
			missingOn = result.status === 'unavailable' ? date : '';
			const next = applyTaxUnit(editor.invoice.withholdings, result.status === 'ok' ? result.value : null, keep, editor.storedTaxUnits);
			if (next !== editor.invoice.withholdings) editor.invoice.withholdings = next;
		});
		return () => {
			stale = true;
		};
	});

	const lookupFailed = $derived(!given && editor.taxUnit === 'failed' && failedOn !== '');

	/** Whether this line's amount is a preview that left out its U.T. subtrahend. */
	const notFinal = (item: { subtrahendKind?: string | null }) => lookupFailed && item.subtrahendKind === 'tax_unit_factor';

	/** Why the last tick was refused (a withholding on a tax the document lacks); empty when none. */
	let refused = $state('');

	function toggle(withholding: Withholding, event: Event) {
		const input = event.currentTarget as HTMLInputElement;
		const applied = editor.invoice.withholdings.some((item) => item.withholdingId === withholding.id);
		const reason = applied ? null : withholdingBlockedReason(withholding, editor.invoice.taxes);
		if (reason) {
			refused = t(reason, { name: withholding.name });
			input.checked = false;
			return;
		}
		refused = '';
		editor.invoice.withholdings = toggleWithholding(editor.invoice.withholdings, withholding, editor.invoice.taxes);
	}

	/** `Name (75 %)`, with `de IVA` for a withholding on one tax. */
	function title(name: string, rate: number, item: { base: string; baseTaxKey?: string | null }, baseTaxId?: number | null): string {
		return item.base === 'tax' ? t('totals.withholding_tax', { name, percent: percent(rate), tax: taxName(item, baseTaxId) }) : `${name} (${percent(rate)})`;
	}

	/** The base tax name: the note's line, else the catalog, else a generic word; never empty. */
	function taxName(item: { baseTaxKey?: string | null }, baseTaxId?: number | null): string {
		return baseTaxName({ baseTaxKey: item.baseTaxKey ?? null, baseTaxId }, editor.invoice.taxes, store.taxes, t('totals.base_tax_generic'));
	}

	function remove(index: number) {
		editor.invoice.withholdings = editor.invoice.withholdings.filter((_, i) => i !== index);
	}
</script>

<EditorSection
	id="editor-withholdings"
	title={t('nav.withholdings')}
	{summary}
	{collapsible}
	alert={(blocked && alertsShown) || lookupFailed}
	hasContent={(editor.isEditing || editor.isDirty) && editor.invoice.withholdings.length > 0}
>
	{#snippet actions()}
		<a href={paths.withholdings}>{t('editor.manage_withholdings')}</a>
	{/snippet}
	{#if empty}
		<p class="muted">{t('editor.no_withholdings')}</p>
	{:else}
		<p class="hint muted">{t('editor.withholdings_hint')}</p>
		<div class="chips">
			{#each choices.catalog as choice (choice.withholding.id)}
				{@const applied = editor.invoice.withholdings.find((item) => item.withholdingId === choice.withholding.id)}
				{@const shown = applied ?? toInvoiceWithholding(choice.withholding, editor.invoice.taxes)}
				{@const amount = money(withholdingAmount({ ...shown, rate: choice.rate }, base, taxesBase, draft, lines), symbol)}
				{@const needsTax = !choice.on && !withholdingApplicable(choice.withholding, editor.invoice.taxes)}
				<label
					class="checkbox"
					class:disabled={needsTax}
					title={choice.changed ? t('editor.withholding_rate_changed', { rate: percent(choice.rate), catalog: percent(choice.withholding.rate) }) : undefined}
				>
					<input type="checkbox" checked={choice.on} disabled={needsTax} aria-describedby={needsTax ? `withholding-needs-tax-${choice.withholding.id}` : undefined} onchange={(event) => toggle(choice.withholding, event)} />
					{title(choice.withholding.name, choice.rate, shown, choice.withholding.baseTaxId)}  ·  {choice.on && notFinal(shown) ? `${amount} (${t('editor.tax_unit_not_final')})` : amount}
				</label>
				{#if needsTax}
					<p id="withholding-needs-tax-{choice.withholding.id}" class="formula muted" data-testid="withholding-needs-tax">{t('editor.withholding_needs_tax', { tax: taxName(shown, choice.withholding.baseTaxId) })}</p>
				{/if}
				{@const formula = taxUnitFormula(shown, draft.amountsVersion, t)}
				{#if formula && choice.on}
					<p class="formula muted">{formula}</p>
				{/if}
				{#if alertsShown && applied && hasSubtrahend(applied, draft.amountsVersion) && !subtrahendConvertible(applied, draft)}
					<p class="alert" role="alert">{t('editor.subtrahend_currency_unavailable', { name: choice.withholding.name, currency: applied.subtrahendCurrencyCode ?? '' })}</p>
				{/if}
			{/each}
			{#each choices.extra as choice (choice.index)}
				<label class="checkbox" title={t('editor.withholding_inactive')}>
					<input type="checkbox" checked onchange={() => remove(choice.index)} />
					{title(choice.withholding.name, choice.withholding.rate, choice.withholding)}  ·  {money(withholdingAmount(choice.withholding, base, taxesBase, draft, lines), symbol)}{notFinal(choice.withholding) ? ` (${t('editor.tax_unit_not_final')})` : ''}
				</label>
				{@const formula = taxUnitFormula(choice.withholding, draft.amountsVersion, t)}
				{#if formula}
					<p class="formula muted">{formula}</p>
				{/if}
				{#if alertsShown && hasSubtrahend(choice.withholding, draft.amountsVersion) && !subtrahendConvertible(choice.withholding, draft)}
					<p class="alert" role="alert">{t('editor.subtrahend_currency_unavailable', { name: choice.withholding.name, currency: choice.withholding.subtrahendCurrencyCode ?? '' })}</p>
				{/if}
			{/each}
		</div>
		{#if lookupFailed}
			<p class="alert" role="alert" data-testid="tax-unit-failed">
				{t('editor.tax_unit_failed', { date: displayDate(failedOn), name: editor.invoice.withholdings.filter((item) => item.subtrahendKind === 'tax_unit_factor').map((item) => item.name).join(', ') })}
				<button type="button" class="btn" data-testid="tax-unit-retry" onclick={() => attempt++}>{t('editor.tax_unit_retry')}</button>
			</p>
		{/if}
		{#if missingOn}
			<p class="alert" role="alert">{t('editor.tax_unit_unavailable', { date: displayDate(missingOn), name: editor.invoice.withholdings.filter((item) => item.subtrahendKind === 'tax_unit_factor').map((item) => item.name).join(', ') })}</p>
		{/if}
		{#if refused}
			<p class="alert" role="alert">{refused}</p>
		{/if}
	{/if}
</EditorSection>

<style>
	p {
		margin: 0;
	}

	.hint {
		font-size: 12.5px;
		margin-bottom: var(--space-sm);
	}

	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-sm) var(--space-lg);
	}

	.formula {
		flex-basis: 100%;
		font-size: 12.5px;
	}

	.checkbox {
		white-space: pre-wrap;
	}

	.checkbox.disabled {
		opacity: 0.6;
	}
</style>
