<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import {
		buildBankSyncPayload,
		cloneDraft,
		draftFromConfig,
		emptyBankSyncDraft,
		emptySecurityAnswer,
		FIELD_ACCOUNT_SUFFIX,
		FIELD_API_KEY,
		FIELD_API_SECRET,
		FIELD_PASSWORD,
		FIELD_SECURITY_ANSWERS,
		FIELD_USERNAME,
		MIN_ACCOUNT_SUFFIX_DIGITS,
		sameBankSyncDraft,
		validateBankSyncDraft,
		type BankAccount,
		type BankSyncConfig,
		type BankSyncDraft,
		type BankSyncProvider,
		type ProviderField
	} from '#lib/domain';
	import { bankSyncErrorMessage, bankSyncFieldLabel } from '#lib/application/bank-sync';
	import { toAppError } from '#lib/application/errors';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../../app.svelte';
	import Modal from '../../components/Modal.svelte';
	import TextField from '../../components/TextField.svelte';

	interface Props {
		bankAccount: BankAccount;
		provider: BankSyncProvider;
		/** Digits suggested for a new configuration. */
		defaultSuffix: string | null;
		/** The configuration changed on the server: the list should reload. */
		onchange: () => void;
		onclose: () => void;
	}

	let { bankAccount, provider, defaultSuffix, onchange, onclose }: Props = $props();

	const FORM_ID = 'bank-sync-form';

	const store = app();
	const bankAccountId = $derived(bankAccount.id ?? 0);
	const readOnly = $derived(!store.canWrite);

	let loading = $state(true);
	let saved = $state<BankSyncConfig | null>(null);
	/* svelte-ignore state_referenced_locally */
	let draft = $state<BankSyncDraft>(emptyBankSyncDraft(defaultSuffix));
	/** What the form held when it was last loaded or saved, for the dirty check. */
	/* svelte-ignore state_referenced_locally */
	let baseline = $state<BankSyncDraft>(emptyBankSyncDraft(defaultSuffix));
	let busy = $state(false);
	let formError = $state<string | null>(null);
	let invalid = $state<{ path: string; message: string } | null>(null);

	const dirty = $derived(saved === null || !sameBankSyncDraft(draft, baseline));
	/** Escape, the backdrop, the close button, Close and Back ask first when something was typed. */
	const requestClose = () => store.dismissForm(!loading && !sameBankSyncDraft(draft, baseline), onclose);
	const reason = $derived(saved?.disabledReason ?? null);

	function show(config: BankSyncConfig | null) {
		saved = config;
		draft = config ? draftFromConfig(config) : emptyBankSyncDraft(defaultSuffix);
		baseline = cloneDraft(draft);
		invalid = null;
		formError = null;
	}

	$effect(() => {
		let current = true;
		const account = store.account;
		if (!account) return;
		void store.take(store.bankSyncService.config(account, bankAccountId)).then((config) => {
			if (!current) return;
			if (config !== undefined) show(config);
			loading = false;
		});
		return () => {
			current = false;
		};
	});

	const invalidAt = (path: string) => invalid?.path === path;

	function fail(path: string, message: string) {
		invalid = { path, message };
	}

	function addQuestion() {
		draft.securityAnswers.push(emptySecurityAnswer());
	}

	function removeQuestion(index: number) {
		draft.securityAnswers.splice(index, 1);
		invalid = null;
	}

	async function save(event?: SubmitEvent) {
		event?.preventDefault();
		const account = store.account;
		if (!account || busy || readOnly) return;
		invalid = null;
		formError = null;
		const problem = validateBankSyncDraft(draft, provider.fields, { passwordSet: saved?.passwordSet ?? false, apiKeySet: saved?.apiKeySet ?? false });
		if (problem) {
			fail(problem.field, t(problem.key, { min: MIN_ACCOUNT_SUFFIX_DIGITS }));
			return;
		}
		busy = true;
		try {
			const wasNew = saved === null;
			show(await store.bankSyncService.save(account, bankAccountId, buildBankSyncPayload($state.snapshot(draft))));
			onchange();
			store.toastOk(t('toast.bank_sync_saved'));
			if (wasNew) onclose();
		} catch (failure) {
			if (store.fail(failure) === null) return;
			const field = toAppError(failure).field();
			const message = bankSyncErrorMessage(failure, t);
			if (field) fail(field, message);
			else formError = message;
		} finally {
			busy = false;
		}
	}

	async function reenable() {
		const account = store.account;
		if (!account || busy || readOnly) return;
		busy = true;
		const result = await store.attempt(store.bankSyncService.enable(account, bankAccountId));
		busy = false;
		if ('error' in result) {
			if (result.error !== null) formError = result.error;
			return;
		}
		show(result.value);
		onchange();
		store.toastOk(t('toast.bank_sync_reenabled'));
	}

	function suffixMin(field: ProviderField): number {
		return field.min ?? MIN_ACCOUNT_SUFFIX_DIGITS;
	}
</script>

{#snippet fieldError(path: string)}
	{#if invalid && invalidAt(path)}<span class="error-text" role="alert">{invalid.message}</span>{/if}
{/snippet}

<Modal title={t('bank_sync.config_title', { name: bankAccount.alias })} width={680} onclose={requestClose}>
	<form id={FORM_ID} class="stack" novalidate onsubmit={save}>
		<p class="muted note">{t('bank_sync.config_intro')}</p>
		{#if provider.id === 'binance'}
			<p class="muted note" data-testid="bank-sync-binance-help">{t('bank_sync.binance_help')}</p>
		{/if}
		{#if readOnly}
			<div class="alert warning" role="status">{t('bank_sync.read_only')}</div>
		{/if}
		{#if loading}
			<p class="muted">{t('bank_sync.config_loading')}</p>
		{:else}
			{#if saved && reason}
				<div class="alert warning" role="alert" data-testid="bank-sync-reason">
					<Icon name="error" />
					{reason === 'login_rejected' ? t('bank_sync.reason_login_rejected') : t('bank_sync.reason_suspended', { count: saved.consecutiveFailures })}
					{#if !readOnly}
						<div class="reenable"><button type="button" class="btn" data-testid="bank-sync-reenable" disabled={busy} onclick={reenable}>{t('bank_sync.reenable')}</button></div>
					{/if}
				</div>
			{/if}
			<fieldset class="stack plain" disabled={readOnly}>
				{#each provider.fields as field (field.key)}
					{#if field.kind === 'text' && field.key === FIELD_USERNAME}
						<div class="field-wrap" class:invalid={invalidAt(field.key)}>
							<TextField
								label={bankSyncFieldLabel(field.key, t)}
								bind:value={draft.username}
								required={field.required}
								autocomplete="off"
								aria-invalid={invalidAt(field.key) ? 'true' : undefined}
							/>
							{@render fieldError(field.key)}
						</div>
					{:else if field.kind === 'secret' && (field.key === FIELD_API_KEY || field.key === FIELD_API_SECRET)}
						{@const isKey = field.key === FIELD_API_KEY}
						{@const stored = isKey ? (saved?.apiKeySet ?? false) : (saved?.passwordSet ?? false)}
						<div class="field field-wrap" class:invalid={invalidAt(field.key)}>
							<label class="field-label" for="bank-sync-{field.key}">{bankSyncFieldLabel(field.key, t)}{#if field.required && !stored}<span class="required" aria-hidden="true">*</span>{/if}</label>
							{#if isKey}
								<input
									id="bank-sync-{field.key}"
									class="input"
									type="password"
									autocomplete="new-password"
									bind:value={draft.username}
									placeholder={stored ? t('bank_sync.secret_saved') : ''}
									aria-invalid={invalidAt(field.key) ? 'true' : undefined}
								/>
							{:else}
								<input
									id="bank-sync-{field.key}"
									class="input"
									type="password"
									autocomplete="new-password"
									bind:value={draft.password}
									placeholder={stored ? t('bank_sync.secret_saved') : ''}
									aria-invalid={invalidAt(field.key) ? 'true' : undefined}
								/>
							{/if}
							{#if stored}<span class="muted note">{t('bank_sync.secret_keep')}</span>{/if}
							{@render fieldError(field.key)}
						</div>
					{:else if field.kind === 'secret' && field.key === FIELD_PASSWORD}
						<div class="field field-wrap" class:invalid={invalidAt(field.key)}>
							<label class="field-label" for="bank-sync-password">{bankSyncFieldLabel(field.key, t)}{#if field.required && !saved?.passwordSet}<span class="required" aria-hidden="true">*</span>{/if}</label>
							<input
								id="bank-sync-password"
								class="input"
								type="password"
								autocomplete="new-password"
								bind:value={draft.password}
								placeholder={saved?.passwordSet ? t('bank_sync.secret_saved') : ''}
								aria-invalid={invalidAt(field.key) ? 'true' : undefined}
							/>
							{#if saved?.passwordSet}<span class="muted note">{t('bank_sync.secret_keep')}</span>{/if}
							{@render fieldError(field.key)}
						</div>
					{:else if field.kind === 'digits' && field.key === FIELD_ACCOUNT_SUFFIX}
						<div class="field-wrap" class:invalid={invalidAt(field.key)}>
							<TextField
								label={bankSyncFieldLabel(field.key, t)}
								bind:value={draft.accountSuffix}
								required={field.required}
								inputmode="numeric"
								maxlength={20}
								autocomplete="off"
								aria-invalid={invalidAt(field.key) ? 'true' : undefined}
							/>
							<span class="muted note">{t('bank_sync.suffix_hint', { min: suffixMin(field) })}</span>
							{@render fieldError(field.key)}
						</div>
					{:else if field.kind === 'question_answer_list' && field.key === FIELD_SECURITY_ANSWERS}
						<div class="stack questions" class:invalid={invalidAt(field.key)}>
							<span class="field-label">{bankSyncFieldLabel(field.key, t)}{#if field.required}<span class="required" aria-hidden="true">*</span>{/if}</span>
							<span class="muted note">{t('bank_sync.questions_hint')}</span>
							{#each draft.securityAnswers as row, index (index)}
								{@const questionPath = `${field.key}[${index}].question`}
								{@const answerPath = `${field.key}[${index}].answer`}
								<div class="qa" data-testid="bank-sync-question">
									<div class="grid-2">
										<div class:invalid={invalidAt(questionPath)}>
											<TextField label={t('bank_sync.question_label', { n: index + 1 })} bind:value={row.question} autocomplete="off" aria-invalid={invalidAt(questionPath) ? 'true' : undefined} />
											{@render fieldError(questionPath)}
										</div>
										<div class="field field-wrap" class:invalid={invalidAt(answerPath)}>
											<label class="field-label" for="bank-sync-answer-{index}">{t('bank_sync.answer_label', { n: index + 1 })}</label>
											<input
												id="bank-sync-answer-{index}"
												class="input"
												type="password"
												autocomplete="new-password"
												bind:value={row.answer}
												placeholder={row.answerSet ? t('bank_sync.secret_saved') : ''}
												aria-invalid={invalidAt(answerPath) ? 'true' : undefined}
											/>
											{@render fieldError(answerPath)}
										</div>
									</div>
									{#if draft.securityAnswers.length > 1 && !readOnly}
										<button
											type="button"
											class="btn btn-icon danger"
											aria-label={t('bank_sync.remove_question', { n: index + 1 })}
											title={t('bank_sync.remove_question', { n: index + 1 })}
											onclick={() => removeQuestion(index)}><Icon name="delete" /></button>
									{/if}
								</div>
							{/each}
							{@render fieldError(field.key)}
							{#if !readOnly}
								<div><button type="button" class="btn" onclick={addQuestion}><Icon name="add" /> {t('bank_sync.add_question')}</button></div>
							{/if}
						</div>
					{/if}
				{/each}
				<label class="checkbox"><input type="checkbox" bind:checked={draft.enabled} /> {t('bank_sync.enable_switch')}</label>
			</fieldset>
			{#if formError}
				<div class="alert" role="alert">{formError}</div>
			{/if}
		{/if}
	</form>

	{#snippet footer()}
		{#if !readOnly}
			{#if !loading && !dirty && !busy}<span id="bank-sync-save-hint" class="muted note idle-hint">{t('bank_sync.save_idle_hint')}</span>{/if}
			<button type="submit" form={FORM_ID} class="btn btn-primary" disabled={loading || !dirty || busy} aria-describedby={!loading && !dirty && !busy ? 'bank-sync-save-hint' : undefined}><Icon name="save" /> {t('bank_sync.save_config')}</button>
		{/if}
		<button type="button" class="btn" onclick={requestClose}>{t('action.close')}</button>
	{/snippet}
</Modal>

<style>
	p {
		margin: 0 0 var(--space-sm);
	}

	.note {
		font-size: 12.5px;
	}

	.plain {
		border: 0;
		padding: 0;
		margin: 0;
		min-width: 0;
	}

	.field-wrap {
		display: flex;
		flex-direction: column;
		gap: 4px;
	}

	.error-text {
		color: var(--danger);
		font-size: 12.5px;
	}

	.invalid :global(.input),
	.invalid :global(.select) {
		border-color: var(--danger);
	}

	.qa {
		display: flex;
		align-items: flex-end;
		gap: var(--space-sm);
	}

	.qa .grid-2 {
		flex: 1;
		min-width: 0;
	}

	.idle-hint {
		margin: 0;
		align-self: center;
	}

	.reenable {
		margin-top: var(--space-sm);
	}
</style>
