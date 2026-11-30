<script lang="ts">
	import { untrack } from 'svelte';
	import { amount, canManageTaxUnits, currentTaxUnit, displayDate, isoDate, TAX_UNIT_FORM_CODES, type NewTaxUnit, type TaxUnit } from '#lib/domain';
	import { TaxUnitDraftError } from '#lib/application/tax-unit';
	import { toAppError } from '#lib/application/errors';
	import { t } from '#lib/i18n/index.svelte';
	import Icon from '../components/Icon.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';
	import DataList, { type Column } from '../components/DataList.svelte';
	import DateField from '../components/DateField.svelte';
	import EmptyState from '../components/EmptyState.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import TextField from '../components/TextField.svelte';

	const store = app();

	let list = $state<TaxUnit[]>([]);
	let loaded = $state(false);
	let draft = $state<NewTaxUnit>({ validFrom: '', value: null, gazetteRef: '' });
	let formError = $state<string | null>(null);
	let saving = $state(false);
	/** Flips when the view is left so late answers are dropped. */
	let alive = true;

	const manage = $derived(canManageTaxUnits(store.user?.role));
	const current = $derived(currentTaxUnit(list, isoDate(new Date())));

	$effect(() => {
		alive = true;
		untrack(() => void reload());
		return () => {
			alive = false;
		};
	});

	async function reload() {
		const fresh = await store.take(store.taxUnitService.all());
		if (!alive || !fresh) return;
		list = fresh;
		loaded = true;
	}

	async function add() {
		if (saving) return;
		saving = true;
		try {
			await store.taxUnitService.add($state.snapshot(draft));
			if (!alive) return;
			draft = { validFrom: '', value: null, gazetteRef: '' };
			formError = null;
			store.toastOk(t('toast.tax_unit_added'));
			await reload();
		} catch (error) {
			if (error instanceof TaxUnitDraftError) formError = t(error.key);
			else if (TAX_UNIT_FORM_CODES.some((code) => toAppError(error).hasCode(code))) formError = store.fail(error);
			else store.report(error);
		} finally {
			saving = false;
		}
	}

	function askDelete(item: TaxUnit) {
		store.confirm({
			title: t('confirm.delete_tax_unit_title'),
			message: t('confirm.delete_tax_unit_message', { value: amount(item.value), date: displayDate(item.validFrom) }),
			confirmLabel: t('tax_units.delete'),
			onConfirm: async () => {
				const done = await store.take(store.taxUnitService.remove(item.id).then(() => true));
				if (done) store.toastOk(t('toast.tax_unit_deleted'));
				await reload();
			}
		});
	}

	const columns: Column<TaxUnit>[] = $derived([
		{ id: 'from', label: t('tax_units.col_valid_from'), cell: from, primary: true },
		{ id: 'value', label: t('tax_units.col_value'), cell: value, align: 'end' },
		{ id: 'gazette', label: t('tax_units.col_gazette'), cell: gazette, hideOnMobile: true },
		{ id: 'source', label: t('tax_units.col_source'), cell: source, hideOnMobile: true }
	]);
</script>

{#snippet from(item: TaxUnit)}<span class="nowrap">{displayDate(item.validFrom)}</span>{/snippet}
{#snippet value(item: TaxUnit)}<span class="nowrap">{amount(item.value)}</span>{/snippet}
{#snippet gazette(item: TaxUnit)}<span class="muted">{item.gazetteRef ?? icons.emptyCell}</span>{/snippet}
{#snippet source(item: TaxUnit)}<span class="badge">{t(item.source === 'seed' ? 'tax_units.source_seed' : 'tax_units.source_manual')}</span>{/snippet}
{#snippet rowActions(item: TaxUnit)}
	<button type="button" class="btn btn-danger" data-testid="tax-unit-delete" onclick={() => askDelete(item)}>{t('tax_units.delete')}</button>
{/snippet}

<div class="page">
	<PageHeader title={t('nav.tax_units')} subtitle={t('tax_units.subtitle')} />

	<section class="card">
		<h2 class="section-title">{t('tax_units.current')}</h2>
		<p data-testid="tax-unit-current">
			{#if current}
				<strong>Bs {amount(current.value)}</strong>
				<span class="muted">({displayDate(current.validFrom)})</span>
			{:else if loaded}
				<span class="muted">{t('tax_units.current_none')}</span>
			{/if}
		</p>
	</section>

	{#if manage}
		<section class="card" data-testid="tax-unit-form">
			<h2 class="section-title">{t('tax_units.add')}</h2>
			<div class="fields">
				<DateField bind:value={draft.validFrom} label={t('tax_units.field_date')} required />
				<div class="field">
					<label class="field-label" for="tax-unit-value">{t('tax_units.field_value')}<span class="required" aria-hidden="true">*</span></label>
					<input id="tax-unit-value" class="input" type="number" min="0" step="any" inputmode="decimal" bind:value={draft.value} />
				</div>
				<TextField bind:value={draft.gazetteRef} label={t('tax_units.field_gazette')} maxlength={200} />
			</div>
			{#if formError}
				<div class="alert" role="alert">{formError}</div>
			{/if}
			<button type="button" class="btn btn-primary" disabled={saving} onclick={add}><Icon name="save" /> {t('tax_units.save')}</button>
		</section>
	{/if}

	<section class="card">
		<div class="row">
			<h2 class="section-title">{t('tax_units.history')}</h2>
			<span class="badge accent">{list.length}</span>
		</div>
		{#if loaded && list.length === 0}
			<EmptyState icon="percent" title={t('tax_units.empty_title')} message={t('tax_units.empty_message')} />
		{:else}
			<DataList rows={list} key={(item) => item.id} {columns} actions={manage ? rowActions : undefined} />
		{/if}
	</section>
</div>

<style>
	p {
		margin: 0 0 var(--space-sm);
	}

	.fields {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(200px, 100%), 260px));
		gap: var(--space-sm) var(--space-md);
		margin: var(--space-sm) 0;
	}

	.nowrap {
		white-space: nowrap;
	}
</style>
