<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { CURRENCY_CODE_MAX_LENGTH, DEFAULT_SUBTRAHEND_CURRENCY, DEFAULT_TAX_UNIT_FACTOR, PRESET_CURRENCIES, inferSubtrahendKind, percent, validateSubtrahendFactor, type SubtrahendKind } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { currencyName } from '../labels';
	import Modal from '../components/Modal.svelte';
	import TextField from '../components/TextField.svelte';
	import { clampRate, focusFirstInvalid, requiredErrors, type FieldErrors } from './parts/forms';

	const FORM_ID = 'withholding-form';

	const store = app();
	// Mounted by the root layout only while `store.withholdingForm` is set; the form
	// object stays the same while the dialog is open.
	const form = store.withholdingForm!;
	const editing = form.withholding.id !== null;
	/** The rate as typed; it is kept between 0 and 100 % when it is committed. */
	let rate = $state<number | null>(form.withholding.rate);
	let kind = $state<SubtrahendKind>(inferSubtrahendKind(form.withholding.subtrahendKind, form.withholding.subtrahend));
	/** The U.T. factor as typed. */
	let factor = $state<number | null>(form.withholding.subtrahendFactor ?? DEFAULT_TAX_UNIT_FACTOR);
	/** The subtrahend as typed; empty or 0 means none. */
	let subtrahend = $state<number | null>(form.withholding.subtrahend ?? null);
	/** Currency of the subtrahend; VES / Bs until the user picks another. */
	let currencyCode = $state(form.withholding.subtrahendCurrencyCode || DEFAULT_SUBTRAHEND_CURRENCY[0]);
	let currencySymbol = $state(form.withholding.subtrahendCurrencySymbol || DEFAULT_SUBTRAHEND_CURRENCY[1]);

	function pickCurrency(code: string, symbol: string) {
		currencyCode = code;
		currencySymbol = symbol;
	}
	let busy = $state(false);
	let errors = $state<FieldErrors>({});

	function commitRate() {
		rate = clampRate(rate ?? 0);
		form.withholding.rate = rate;
	}

	function close() {
		store.withholdingForm = null;
	}

	/** What the user can change, serialized: the dialog is dirty when it differs from how it opened. */
	const typed = () => JSON.stringify([$state.snapshot(form.withholding), rate, kind, factor, subtrahend, currencyCode, currencySymbol]);
	const opened = typed();
	/** Escape, the backdrop, the close button, Cancel and Back ask first when something was typed. */
	const requestClose = () => store.dismissForm(typed() !== opened, close);

	async function save(event: SubmitEvent) {
		event.preventDefault();
		const account = store.account;
		const current = store.withholdingForm;
		if (!account || !current || busy) return;
		commitRate();
		errors = requiredErrors({ name: current.withholding.name }, t('form.field_required'));
		if (Object.keys(errors).length > 0) {
			current.error = null;
			await focusFirstInvalid(document.getElementById(FORM_ID));
			return;
		}
		if (form.withholding.base === 'tax' && form.withholding.baseTaxId == null) {
			form.error = t('withholdings.base_tax_required');
			return;
		}
		if (kind === 'tax_unit_factor') {
			const problem = validateSubtrahendFactor(factor);
			if (problem) {
				form.error = t(problem);
				return;
			}
		}
		const has = kind === 'fixed' && subtrahend !== null && Number.isFinite(subtrahend) && subtrahend > 0;
		form.withholding.subtrahendKind = kind === 'fixed' && !has ? 'none' : kind;
		form.withholding.subtrahendFactor = kind === 'tax_unit_factor' ? factor : null;
		form.withholding.subtrahend = has ? subtrahend : null;
		form.withholding.subtrahendCurrencyCode = has ? currencyCode.trim().toUpperCase() : null;
		form.withholding.subtrahendCurrencySymbol = has ? currencySymbol.trim() : null;
		const wasEditing = current.withholding.id !== null;
		busy = true;
		try {
			const saved = await store.saveWithholding(account, $state.snapshot(current.withholding));
			store.withholdingForm = null;
			store.toastOk(t(wasEditing ? 'toast.withholding_updated' : 'toast.withholding_created', { name: saved.name }));
		} catch (error) {
			const text = store.fail(error);
			if (text && store.withholdingForm) store.withholdingForm.error = text;
		} finally {
			busy = false;
		}
	}
</script>

<Modal title={t(editing ? 'withholdings.edit' : 'withholdings.new')} width={480} onclose={requestClose}>
	<form id={FORM_ID} class="stack" novalidate onsubmit={save}>
		{#if editing}
			<p class="muted hint">{t('withholdings.edit_hint')}</p>
		{/if}
		<!-- svelte-ignore a11y_autofocus -->
		<TextField label={t('withholdings.field_name')} bind:value={form.withholding.name} bind:error={errors.name} placeholder={t('withholdings.name_hint')} required autofocus={!editing} />
		<div class="field rate">
			<label class="field-label" for="withholding-form-rate">{t('withholdings.col_rate')}<span class="required" aria-hidden="true">*</span></label>
			<div class="row">
				<input id="withholding-form-rate" class="input" type="number" min="0" max="100" step="0.1" bind:value={rate} onchange={commitRate} />
				<span class="muted">%</span>
			</div>
		</div>
		<div class="field">
			<label class="field-label" for="withholding-form-base">{t('withholdings.col_base')}</label>
			<select id="withholding-form-base" class="select" bind:value={form.withholding.base}>
				<option value="subtotal">{t('withholdings.base_subtotal')}</option>
				<option value="taxes">{t('withholdings.base_taxes')}</option>
				<option value="tax">{t('withholdings.base_tax')}</option>
			</select>
		</div>
		{#if form.withholding.base === 'tax'}
			<div class="field">
				<label class="field-label" for="withholding-form-base-tax">{t('withholdings.field_base_tax')}<span class="required" aria-hidden="true">*</span></label>
				<select id="withholding-form-base-tax" class="select" bind:value={form.withholding.baseTaxId}>
					<option value={null}>{t('withholdings.base_tax_pick')}</option>
					{#each store.taxes as tax (tax.id)}
						<option value={tax.id}>{tax.name} ({percent(tax.rate)})</option>
					{/each}
				</select>
				{#if editing && form.withholding.baseTaxId == null}
					<p class="alert" role="alert">{t('withholdings.base_tax_deleted')}</p>
				{/if}
			</div>
		{/if}
		<div class="field">
			<label class="field-label" for="withholding-form-kind">{t('withholdings.field_subtrahend_kind')}</label>
			<select id="withholding-form-kind" class="select" bind:value={kind}>
				<option value="none">{t('withholdings.kind_none')}</option>
				<option value="fixed">{t('withholdings.kind_fixed')}</option>
				<option value="tax_unit_factor">{t('withholdings.kind_tax_unit')}</option>
			</select>
		</div>
		{#if kind === 'tax_unit_factor'}
			<div class="field rate">
				<label class="field-label" for="withholding-form-factor">{t('withholdings.field_factor')}<span class="required" aria-hidden="true">*</span></label>
				<input id="withholding-form-factor" class="input" type="number" min="0" step="any" bind:value={factor} />
				<p class="muted hint">{t('withholdings.factor_hint')}</p>
			</div>
		{/if}
		{#if kind === 'fixed'}
		<div class="field rate">
			<label class="field-label" for="withholding-form-subtrahend">{t('withholdings.field_subtrahend')}</label>
			<input id="withholding-form-subtrahend" class="input" type="number" min="0" step="0.01" bind:value={subtrahend} />
			<div class="choices">
				{#each PRESET_CURRENCIES as [code, symbol] (code)}
					<button
						type="button"
						class="choice"
						title={currencyName(code)}
						aria-pressed={currencyCode.trim().toUpperCase() === code && currencySymbol === symbol}
						onclick={() => pickCurrency(code, symbol)}>{symbol}&nbsp;&nbsp;{code}</button
					>
				{/each}
			</div>
			<div class="currency">
				<div class="short"><TextField label={t('settings.code')} bind:value={currencyCode} placeholder="USD" maxlength={CURRENCY_CODE_MAX_LENGTH} /></div>
				<div class="short"><TextField label={t('settings.symbol')} bind:value={currencySymbol} placeholder="$" /></div>
			</div>
			<p class="muted hint">{t('withholdings.subtrahend_hint')}</p>
		</div>
		{/if}
		<label class="checkbox"><input type="checkbox" bind:checked={form.withholding.active} /> {t('withholdings.active_check')}</label>
		<label class="checkbox" class:disabled={!form.withholding.active}>
			<input type="checkbox" bind:checked={form.withholding.isDefault} disabled={!form.withholding.active} />
			{t('withholdings.default_check')}
		</label>
		{#if form.error}
			<div class="alert" role="alert">{form.error}</div>
		{/if}
	</form>

	{#snippet footer()}
		<button type="submit" form={FORM_ID} class="btn btn-primary" disabled={busy}><Icon name="save" /> {t('withholdings.save')}</button>
		<button type="button" class="btn" onclick={requestClose}>{t('action.cancel')}</button>
	{/snippet}
</Modal>

<style>
	.hint {
		margin: 0;
		font-size: 12.5px;
	}

	.rate input {
		width: 100%;
		max-width: 140px;
	}

	.choices {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-sm);
	}

	.choice {
		min-height: 32px;
		padding: 0 12px;
		border-radius: var(--radius-md);
		border: 1px solid var(--border);
		background: var(--surface-alt);
		color: var(--text-muted);
		font: inherit;
		cursor: pointer;
	}

	.choice[aria-pressed='true'] {
		border: 1.5px solid var(--accent);
		background: var(--accent-soft);
		color: var(--text);
	}

	.currency {
		display: flex;
		gap: var(--space-sm);
	}

	.currency .short {
		flex: 0 1 110px;
		min-width: 0;
	}

	.checkbox.disabled {
		opacity: 0.55;
		cursor: default;
	}
</style>
