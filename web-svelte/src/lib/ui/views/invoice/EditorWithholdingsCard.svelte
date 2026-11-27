<script lang="ts">
	import { money, percent, subtotal, taxesTotal, toInvoiceWithholding, hasSubtrahend, subtrahendConvertible, withholdingAmount, type Withholding } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '#lib/ui/app.svelte';
	import type { EditorState } from '#lib/ui/editor.svelte';
	import { paths } from '#lib/ui/paths';
	import { editorDocument, subtrahendAlertVisible, toggleWithholding, withholdingChoices } from './rules';

	/** The editor to bind to; the invoice editor when omitted (the recurring template form passes its own). */
	let { editor: given }: { editor?: EditorState } = $props();

	const store = app();
	const editor = $derived(given ?? store.editor);
	const symbol = $derived(editor.invoice.currencySymbol);
	const draft = $derived(editorDocument(editor.invoice, editor.items));
	const base = $derived(subtotal(draft));
	const taxesBase = $derived(taxesTotal(draft));
	const choices = $derived(withholdingChoices(store.withholdings, editor.invoice.withholdings));
	const alertsShown = $derived(subtrahendAlertVisible(editor.items, editor.invoice.currencyCode, editor.initialCurrencyCode));
	const empty = $derived(choices.catalog.length === 0 && editor.invoice.withholdings.length === 0);

	function toggle(withholding: Withholding) {
		editor.invoice.withholdings = toggleWithholding(editor.invoice.withholdings, withholding);
	}

	function remove(index: number) {
		editor.invoice.withholdings = editor.invoice.withholdings.filter((_, i) => i !== index);
	}
</script>

<section class="card">
	<div class="head">
		<h2 class="section-title">{t('nav.withholdings')}</h2>
		<a href={paths.withholdings}>{t('editor.manage_withholdings')}</a>
	</div>
	{#if empty}
		<p class="muted">{t('editor.no_withholdings')}</p>
	{:else}
		<p class="hint muted">{t('editor.withholdings_hint')}</p>
		<div class="chips">
			{#each choices.catalog as choice (choice.withholding.id)}
				{@const applied = editor.invoice.withholdings.find((item) => item.withholdingId === choice.withholding.id)}
				{@const shown = applied ?? toInvoiceWithholding(choice.withholding)}
				{@const amount = money(withholdingAmount({ ...shown, rate: choice.rate }, base, taxesBase, editor.invoice), symbol)}
				<label
					class="checkbox"
					title={choice.changed ? t('editor.withholding_rate_changed', { rate: percent(choice.rate), catalog: percent(choice.withholding.rate) }) : undefined}
				>
					<input type="checkbox" checked={choice.on} onchange={() => toggle(choice.withholding)} />
					{choice.withholding.name} ({percent(choice.rate)})  ·  {amount}
				</label>
				{#if alertsShown && applied && hasSubtrahend(applied) && !subtrahendConvertible(applied, editor.invoice)}
					<p class="alert" role="alert">{t('editor.subtrahend_currency_unavailable', { name: choice.withholding.name, currency: applied.subtrahendCurrencyCode ?? '' })}</p>
				{/if}
			{/each}
			{#each choices.extra as choice (choice.index)}
				<label class="checkbox" title={t('editor.withholding_inactive')}>
					<input type="checkbox" checked onchange={() => remove(choice.index)} />
					{choice.withholding.name} ({percent(choice.withholding.rate)})  ·  {money(withholdingAmount(choice.withholding, base, taxesBase, editor.invoice), symbol)}
				</label>
				{#if alertsShown && hasSubtrahend(choice.withholding) && !subtrahendConvertible(choice.withholding, editor.invoice)}
					<p class="alert" role="alert">{t('editor.subtrahend_currency_unavailable', { name: choice.withholding.name, currency: choice.withholding.subtrahendCurrencyCode ?? '' })}</p>
				{/if}
			{/each}
		</div>
	{/if}
</section>

<style>
	.head {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: var(--space-sm);
	}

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
