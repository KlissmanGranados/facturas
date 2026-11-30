<script lang="ts">
	import { AMOUNTS_IN, type AmountsIn } from '#lib/domain';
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
	}

	let { amountsIn, options, currencyCode, rateCurrencyCode, onamounts, onpick, id, testid, stacked = false, note = null, required = false }: Props = $props();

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

<fieldset class="amounts" data-testid={testid}>
	<legend class="field-label">{t('recurring.amounts_in')}{#if required}<span class="required" aria-hidden="true">*</span>{/if}</legend>
	{#each AMOUNTS_IN as choice (choice)}
		<label class="checkbox">
			<input type="radio" name="{id}-amounts-in" value={choice} checked={amountsIn === choice} onchange={() => onamounts(choice)} />
			{t(amountsKeys[choice])}
		</label>
	{/each}
</fieldset>
<div class="fields" class:stacked>
	<div class="field">
		<label class="field-label" for="{id}-currency">{t(isBase ? 'recurring.currency_final' : 'recurring.currency')}{#if required}<span class="required" aria-hidden="true">*</span>{/if}</label>
		<select id="{id}-currency" class="select" value={codeOf(currencyCode)} onchange={(event) => pick(event, 'currency', currencyCode)}>
			{#each options as option (option.code)}
				<option value={option.code}>{option.symbol}  {option.code} — {option.name}</option>
			{/each}
		</select>
	</div>
	<div class="field">
		<label class="field-label" for="{id}-rate-currency">{t(isBase ? 'recurring.rate_currency_base' : 'recurring.rate_currency')}</label>
		<select id="{id}-rate-currency" class="select" value={codeOf(rateCurrencyCode)} onchange={(event) => pick(event, 'rate', rateCurrencyCode)}>
			{#each options as option (option.code)}
				<option value={option.code}>{option.symbol}  {option.code} — {option.name}</option>
			{/each}
		</select>
	</div>
</div>
{#if note}<p class="muted hint">{note}</p>{/if}

<style>
	.fields {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
		gap: var(--space-md);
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

	.fields.stacked {
		grid-template-columns: 1fr;
	}

	.hint {
		margin: 0;
		font-size: 12.5px;
	}
</style>
