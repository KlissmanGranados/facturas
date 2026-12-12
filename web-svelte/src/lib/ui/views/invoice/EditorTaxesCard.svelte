<script lang="ts">
	import { money, percent, subtotal, taxAmount, toInvoiceTax, type Tax } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '#lib/ui/app.svelte';
	import type { EditorState } from '#lib/ui/editor.svelte';
	import { paths } from '#lib/ui/paths';
	import EditorSection from './EditorSection.svelte';
	import { appliedSummary, editorDocument, removeTaxLine, taxChoices, toggleTax } from './rules';

	/** The editor to bind to; the invoice editor when omitted (the recurring template form passes its own). */
	/** `collapsible` folds the card on phones (the invoice editor); the recurring form keeps it always open. */
	let { editor: given, collapsible = false }: { editor?: EditorState; collapsible?: boolean } = $props();

	const store = app();
	const editor = $derived(given ?? store.editor);
	const symbol = $derived(editor.invoice.currencySymbol);
	const draft = $derived(editorDocument(editor.invoice, editor.items));
	const base = $derived(subtotal(draft));
	const choices = $derived(taxChoices(store.taxes, editor.invoice.taxes));
	const empty = $derived(choices.catalog.length === 0 && editor.invoice.taxes.length === 0);

	const summary = $derived(
		appliedSummary(
			editor.invoice.taxes.map((tax) => `${tax.name} ${percent(tax.rate)}`),
			{ none: 'editor.summary_taxes_none', one: 'editor.summary_taxes_one', many: 'editor.summary_taxes_many' },
			t
		)
	);

	function toggle(tax: Tax) {
		const position = editor.invoice.taxes.findIndex((item) => item.taxId === tax.id);
		if (position >= 0) remove(position);
		else editor.invoice.taxes = toggleTax(editor.invoice.taxes, tax);
	}

	/** A withholding on the removed tax goes with it, and the user is told. */
	function remove(index: number) {
		const result = removeTaxLine(editor.invoice.taxes, editor.invoice.withholdings, index);
		editor.invoice.taxes = result.taxes;
		editor.invoice.withholdings = result.withholdings;
		if (result.dropped.length > 0) store.toastOk(t('editor.withholding_dropped', { names: result.dropped.map((item) => item.name).join(', ') }));
	}
</script>

<EditorSection id="editor-taxes" title={t('nav.taxes')} {summary} {collapsible} hasContent={(editor.isEditing || editor.isDirty) && editor.invoice.taxes.length > 0}>
	{#snippet actions()}
		<a href={paths.taxes}>{t('editor.manage_taxes')}</a>
	{/snippet}
	{#if empty}
		<p class="muted">{t('editor.no_taxes')}</p>
	{:else}
		<p class="hint muted">{t('editor.taxes_hint')}</p>
		<div class="chips">
			{#each choices.catalog as choice (choice.tax.id)}
				{@const amount = money(taxAmount({ ...toInvoiceTax(choice.tax, editor.invoice.taxes), rate: choice.rate }, base, draft.amountsVersion), symbol)}
				<label
					class="checkbox"
					title={choice.changed ? t('editor.tax_rate_changed', { rate: percent(choice.rate), catalog: percent(choice.tax.rate) }) : undefined}
				>
					<input type="checkbox" checked={choice.on} onchange={() => toggle(choice.tax)} />
					{choice.tax.name} ({percent(choice.rate)})  ·  {amount}
				</label>
			{/each}
			{#each choices.extra as choice (choice.index)}
				<label class="checkbox" title={t('editor.tax_inactive')}>
					<input type="checkbox" checked onchange={() => remove(choice.index)} />
					{choice.tax.name} ({percent(choice.tax.rate)})  ·  {money(taxAmount(choice.tax, base, draft.amountsVersion), symbol)}
				</label>
			{/each}
		</div>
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

	.checkbox {
		white-space: pre-wrap;
	}
</style>
