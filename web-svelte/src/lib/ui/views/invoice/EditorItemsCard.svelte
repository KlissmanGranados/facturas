<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { tick } from 'svelte';
	import { convertedUnitPrice, money, newInvoiceItem, pricedInvoice } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '#lib/ui/app.svelte';
	import type { EditorState } from '#lib/ui/editor.svelte';
	import AmountInput from './AmountInput.svelte';
	import TotalsPanel from './TotalsPanel.svelte';
	import { editorDocument, lineAmounts, lineErrorKey, nextLine } from './rules';

	const MAX_QUANTITY = 1_000_000_000;
	const MAX_PRICE = 1_000_000_000_000;

	/** The editor to bind to; the invoice editor when omitted (the recurring template form passes its own). */
	let { editor: given, pricesInBase = false }: { editor?: EditorState; pricesInBase?: boolean } = $props();

	const store = app();
	const editor = $derived(given ?? store.editor);
	/** A base note prices each line in the rate currency; the server converts it, so the lines and totals show the converted price. */
	const noteBase = $derived(given === undefined && editor.invoice.amountsIn === 'base');
	/** Base-currency templates price the lines in the rate currency; totals then stay in it, unconverted. */
	const inputInBase = $derived(pricesInBase || noteBase);
	const symbol = $derived(inputInBase ? editor.invoice.rateCurrencySymbol : editor.invoice.currencySymbol);
	const noteSymbol = $derived(editor.invoice.currencySymbol);
	const converted = (item: (typeof editor.items)[number]) => convertedUnitPrice(item.baseUnitPrice ?? 0, editor.invoice.exchangeRate, editor.invoice.amountsVersion);
	const draft = $derived.by(() => {
		const document = pricedInvoice(editorDocument(editor.invoice, editor.items));
		return pricesInBase
			? { ...document, currencyCode: document.rateCurrencyCode, currencySymbol: document.rateCurrencySymbol, exchangeRate: 1 }
			: document;
	});
	let lines: HTMLDivElement | undefined = $state();

	async function focusLine(index: number) {
		await tick();
		lines?.querySelector<HTMLInputElement>(`[data-line="${index}"]`)?.focus();
	}

	function addLine() {
		editor.items.push(newInvoiceItem());
		void focusLine(editor.items.length - 1);
	}

	/** Enter in a description goes to the next line, adding one after the last. */
	function onDescriptionKey(event: KeyboardEvent, index: number) {
		if (event.key !== 'Enter' || event.isComposing) return;
		event.preventDefault();
		const next = nextLine(index, editor.items.length);
		if (next.add) editor.items.push(newInvoiceItem());
		void focusLine(next.focus);
	}

	function removeLine(index: number) {
		for (const field of ['quantity', 'price'] as const) delete editor.errors[lineErrorKey(editor.items[index], field)];
		editor.items.splice(index, 1);
	}
</script>

<section class="card">
	<h2 class="section-title">{t('editor.items')}</h2>
	<p class="hint muted">{t('editor.items_hint')}</p>

	<div class="lines" bind:this={lines}>
		<div class="line head" aria-hidden="true">
			<span>{t('col.description').toUpperCase()}</span>
			<span class="num">{t('col.quantity').toUpperCase()}</span>
			<span class="num">{t('col.unit_price').toUpperCase()}</span>
			<span class="num">{t('col.amount').toUpperCase()}</span>
			<span></span>
		</div>
		{#each editor.items as item, i (i)}
			{@const quantityKey = lineErrorKey(item, 'quantity')}
			{@const priceKey = lineErrorKey(item, 'price')}
			{@const amounts = lineAmounts(item, { amountsVersion: editor.invoice.amountsVersion, noteBase, symbol, noteSymbol, exchangeRate: editor.invoice.exchangeRate })}
			<div class="line">
				<input
					class="input"
					data-line={i}
					bind:value={item.description}
					placeholder={t('editor.item_hint')}
					aria-label={t('col.description')}
					enterkeyhint="next"
					aria-invalid={i === 0 && editor.errors.items ? 'true' : undefined}
					aria-describedby={i === 0 && editor.errors.items ? 'editor-items-error' : undefined}
					oninput={() => delete editor.errors.items}
					onkeydown={(event) => onDescriptionKey(event, i)}
				/>
				<label class="cell qty">
					<span class="cell-label">{t('col.quantity')}</span>
					<AmountInput
						class="input num"
						max={MAX_QUANTITY}
						step="0.001"
						title={t('editor.drag_hint')}
						aria-label={t('col.quantity')}
						positive
						errorId="{quantityKey}-error"
						bind:error={editor.errors[quantityKey]}
						bind:value={item.quantity}
					/>
				</label>
				<label class="cell price-cell">
					<span class="cell-label">{t('col.unit_price')}</span>
					<span class="price">
					<span class="box">
					<span class="symbol muted">{symbol.trim()}</span>
					{#if noteBase}
						<AmountInput
							class="input num"
							max={MAX_PRICE}
							step="0.01"
							title={t('editor.drag_hint')}
							aria-label={t('col.unit_price')}
							data-testid="editor-base-price"
							errorId="{priceKey}-error"
							bind:error={editor.errors[priceKey]}
							bind:value={item.baseUnitPrice}
						/>
					{:else}
						<AmountInput
							class="input num"
							max={MAX_PRICE}
							step="0.01"
							title={t('editor.drag_hint')}
							aria-label={t('col.unit_price')}
							errorId="{priceKey}-error"
							bind:error={editor.errors[priceKey]}
							bind:value={item.unitPrice}
						/>
					{/if}
					</span>
					{#if noteBase}
						<span class="converted muted num" data-testid="editor-converted-price">= {money(converted(item), noteSymbol)}</span>
					{/if}
					</span>
				</label>
				<div class="cell total">
					<span class="cell-label">{t('col.amount')}</span>
					<strong class="num" data-testid="editor-line-amount">{amounts.primary}</strong>
					{#if amounts.secondary}<span class="converted muted num" data-testid="editor-line-approx">{amounts.secondary}</span>{/if}
				</div>
				<button
					type="button"
					class="btn btn-icon remove"
					disabled={editor.items.length <= 1}
					title={t('editor.remove_line')}
					aria-label={t('editor.remove_line')}
					onclick={() => removeLine(i)}
				>
					<Icon name="close" />
				</button>
				{#each [[quantityKey, t('col.quantity')], [priceKey, t('col.unit_price')]] as [key, name] (key)}
					{#if editor.errors[key]}<p id="{key}-error" class="field-error line-error">{name}: {editor.errors[key]}</p>{/if}
				{/each}
			</div>
		{/each}
	</div>
	{#if editor.errors.items}<p id="editor-items-error" class="field-error">{editor.errors.items}</p>{/if}

	<button type="button" class="add" onclick={addLine}><Icon name="add" /> {t('editor.add_line')}</button>
	<hr />
	<TotalsPanel invoice={draft} />
</section>

<style>
	.hint {
		margin: 0 0 var(--space-sm);
		font-size: 12.5px;
	}

	.lines {
		display: flex;
		flex-direction: column;
		gap: 6px;
	}

	.line {
		display: grid;
		grid-template-columns: minmax(140px, 1fr) 64px 176px 112px 32px;
		gap: 6px;
		/* Top-aligned so the price's "=" note under its box does not push the inputs out of line. */
		align-items: start;
	}

	/* The non-input cells take an input's height so they sit centred on the input row. */
	.remove {
		min-height: 34px;
	}

	.cell {
		display: contents;
	}

	.cell-label {
		display: none;
	}

	/* The amount cell holds the amount and, in base mode, its "≈" line: one grid column, stacked. */
	.cell.total {
		display: flex;
		flex-direction: column;
		align-items: flex-end;
		justify-content: center;
		min-height: 34px;
		min-width: 0;
		text-align: right;
		overflow-wrap: anywhere;
	}

	.head {
		font-size: 11.5px;
		font-weight: 700;
		color: var(--text-muted);
		padding-bottom: 6px;
		border-bottom: 1px solid var(--border);
	}

	.price {
		display: block;
	}

	/* The prefix is placed against the input box alone, not the wrapper that also holds the "=" note under it. */
	.box {
		position: relative;
		display: block;
	}

	.line-error {
		grid-column: 1 / -1;
		margin: 0;
	}

	.price :global(.input) {
		padding-left: 28px;
	}

	.converted {
		display: block;
		margin-top: 2px;
		font-size: 11.5px;
		text-align: right;
	}

	.symbol {
		position: absolute;
		left: 8px;
		top: 50%;
		transform: translateY(-50%);
		font-size: 12.5px;
		pointer-events: none;
	}

	.add {
		margin-top: var(--space-xs);
		border: 0;
		background: transparent;
		color: var(--accent-hover);
		font: inherit;
		font-weight: 700;
		padding: 6px 0;
		cursor: pointer;
	}

	/* Stacked lines: description (and remove) on the first row, quantity and price on the second, the amount on the third. Also serves the form pane at tablet widths. */
	@media (max-width: 1209px) {
		.head {
			display: none;
		}

		.line {
			grid-template-columns: 96px minmax(0, 1fr) 44px;
			gap: 8px;
			padding: 12px;
			border: 1px solid var(--border);
			border-radius: var(--radius-md);
			align-items: end;
		}

		.line > .input {
			grid-column: 1 / 3;
		}

		.remove {
			grid-column: 3;
			grid-row: 1;
			width: 44px;
			min-height: 44px;
			justify-content: center;
		}

		.cell {
			display: flex;
			flex-direction: column;
			gap: 4px;
			min-width: 0;
		}

		.price-cell {
			grid-column: 2 / 4;
		}

		/* Quantity and price share their label and input rows; the price's "=" note hangs below without lifting it. */
		.qty,
		.price-cell {
			align-self: start;
		}

		.cell-label {
			display: block;
			font-size: 11.5px;
			font-weight: 700;
			color: var(--text-muted);
		}

		.cell.total {
			grid-column: 1 / -1;
			display: grid;
			grid-template-columns: auto minmax(0, 1fr);
			align-items: baseline;
			column-gap: 8px;
			text-align: right;
			overflow-wrap: anywhere;
		}

		.total .num {
			grid-column: 2;
		}

		.total .converted {
			grid-column: 2;
			margin-top: 0;
		}
	}

	hr {
		border: 0;
		border-top: 1px solid var(--border);
		margin: var(--space-sm) 0;
	}
</style>
