<script lang="ts">
	import { AMOUNTS_IN, currencyOptionLabel, type AmountsIn } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import type { CurrencyOption } from '../invoice/rules';

	/**
	 * "Which currency do you set the amounts in?" block shared by the recurring template form and the
	 * note editor: the amounts-in choice and the two currency selects. In `base` mode the first select
	 * is the final (note) currency and the second the base one; in `invoice` mode the second is the
	 * reference (rate) currency.
	 */
	interface Props {
		amountsIn: AmountsIn;
		/** Options of both selects. */
		options: CurrencyOption[];
		currencyCode: string;
		rateCurrencyCode: string;
		onamounts: (value: AmountsIn) => void;
		onpick: (kind: 'currency' | 'rate', code: string) => void;
		/** Prefix of the element ids and the radio name (`{id}-currency`, `{id}-rate-currency`). */
		id: string;
		/** `data-testid` of the amounts-in fieldset. */
		testid?: string;
		/** Selects one under the other, each across the whole card. */
		stacked?: boolean;
		/** Hint under the selects for the current mode; none when omitted. */
		note?: string | null;
		/** Mark the required fields with an asterisk. */
		required?: boolean;
		/** Wraps the whole block in a fieldset with the "Conversión" legend. */
		grouped?: boolean;
		/** Id of the message explaining why the pair is not acceptable; both selects are then marked invalid and linked to it. */
		invalidId?: string;
	}

	let { amountsIn, options, currencyCode, rateCurrencyCode, onamounts, onpick, id, testid, stacked = false, note = null, required = false, grouped = false, invalidId }: Props = $props();

	const isBase = $derived(amountsIn === 'base');
	const amountsKeys = { invoice: 'recurring.amounts_invoice', base: 'recurring.amounts_base' } as const;
	const same = (a: string, b: string) => a.trim().toUpperCase() === b.trim().toUpperCase();
	const codeOf = (code: string) => options.find((option) => same(option.code, code))?.code;

	/** Reverts the select to the current code so the parent decides the change (it may be async). */
	function pick(event: Event & { currentTarget: HTMLSelectElement }, kind: 'currency' | 'rate', current: string) {
		const select = event.currentTarget;
		const code = select.value;
		select.value = codeOf(current) ?? code;
		onpick(kind, code);
	}
</script>

<svelte:element this={grouped ? 'fieldset' : 'div'} class={grouped ? 'conversion' : 'plain'}>
	{#if grouped}<legend class="legend">{t('editor.conversion')}</legend>{/if}
	<fieldset class="amounts" data-testid={testid}>
		<legend class="field-label">{t('recurring.amounts_in')}{#if required}<span class="required" aria-hidden="true">*</span>{/if}</legend>
		<div class="segmented">
			{#each AMOUNTS_IN as choice (choice)}
				<label class="segment">
					<input type="radio" name="{id}-amounts-in" value={choice} checked={amountsIn === choice} onchange={() => onamounts(choice)} />
					<span>{t(amountsKeys[choice])}</span>
				</label>
			{/each}
		</div>
	</fieldset>
	<div class="fields" class:stacked>
		<div class="field">
			<label class="field-label" for="{id}-currency">{t(isBase ? 'recurring.currency_final' : 'recurring.currency')}{#if required}<span class="required" aria-hidden="true">*</span>{/if}</label>
			<select id="{id}-currency" class="select" aria-invalid={invalidId ? 'true' : undefined} aria-describedby={invalidId} value={codeOf(currencyCode)} onchange={(event) => pick(event, 'currency', currencyCode)}>
				{#each options as option (option.code)}
					<option value={option.code}>{currencyOptionLabel(option.symbol, option.code, option.name)}</option>
				{/each}
			</select>
		</div>
		<div class="field">
			<label class="field-label" for="{id}-rate-currency">{t(isBase ? 'recurring.rate_currency_base' : 'recurring.rate_currency')}</label>
			<select id="{id}-rate-currency" class="select" aria-invalid={invalidId ? 'true' : undefined} aria-describedby={invalidId} value={codeOf(rateCurrencyCode)} onchange={(event) => pick(event, 'rate', rateCurrencyCode)}>
				{#each options as option (option.code)}
					<option value={option.code}>{currencyOptionLabel(option.symbol, option.code, option.name)}</option>
				{/each}
			</select>
		</div>
	</div>
	{#if note}<p class="muted hint">{note}</p>{/if}
</svelte:element>

<style>
	.conversion,
	.plain {
		display: flex;
		flex-direction: column;
		gap: var(--space-sm);
		margin: 0;
		padding: 0;
		border: 0;
		min-width: 0;
		container-type: inline-size;
	}

	.conversion {
		padding: var(--space-md);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
	}

	.legend {
		padding: 0 var(--space-xs, 6px);
		font-size: 13px;
		font-weight: 600;
		color: var(--text-muted);
	}

	.fields {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
		gap: var(--space-md);
	}

	.fields.stacked {
		grid-template-columns: 1fr;
	}

	@container (min-width: 560px) {
		.fields.stacked {
			grid-template-columns: 1fr 1fr;
		}
	}

	.amounts {
		display: flex;
		flex-direction: column;
		gap: var(--space-xs, 6px);
		margin: 0;
		padding: 0;
		border: 0;
		min-width: 0;
	}

	.segmented {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 2px;
		padding: 2px;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface-alt);
	}

	.segment {
		position: relative;
		display: flex;
		align-items: center;
		justify-content: center;
		min-height: 44px;
		padding: 4px 10px;
		border-radius: calc(var(--radius-md) - 2px);
		text-align: center;
		font-size: 13px;
		line-height: 1.25;
		color: var(--text-muted);
		cursor: pointer;
	}

	.segment input {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		margin: 0;
		opacity: 0;
		cursor: pointer;
	}

	.segment:has(input:checked) {
		background: var(--surface);
		color: var(--text);
		font-weight: 600;
		box-shadow: 0 1px 2px rgb(0 0 0 / 0.15);
	}

	.segment:has(input:focus-visible) {
		outline: 2px solid var(--accent);
		outline-offset: 1px;
	}

	.hint {
		margin: 0;
		font-size: 12.5px;
	}
</style>
