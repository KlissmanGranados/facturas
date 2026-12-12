<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import Modal from './Modal.svelte';

	const store = app();
</script>

{#if store.confirmRequest}
	{@const request = store.confirmRequest}
	<Modal title={request.title} width={420} role="alertdialog" describedby="confirm-message" zIndex={60} closeButton={false} onclose={() => store.resolveConfirm(false)}>
		{#snippet icon()}<span class="icon"><Icon name="error" /></span>{/snippet}
		<p id="confirm-message" class="muted message">{request.message}</p>
		{#if request.textEntry}
			<div class="field choice">
				<label class="field-label" for="confirm-required-text">{request.textEntry.label}</label>
				<input
					id="confirm-required-text"
					class="input"
					type="text"
					autocomplete="off"
					data-testid={request.textEntry.testId ?? 'confirm-required-text'}
					bind:value={request.textEntry.value}
				/>
			</div>
		{/if}
		{#each [request.select, request.extraSelect] as select, index (index)}
			{#if select}
				<div class="field choice">
					<label class="field-label" for="confirm-select-{index}">{select.label}</label>
					<select id="confirm-select-{index}" class="select" data-testid={select.testId ?? 'confirm-select'} value={select.value} onchange={(event) => (select.value = Number(event.currentTarget.value))}>
						{#each select.options as option (option.value)}
							<option value={option.value}>{option.label}</option>
						{/each}
					</select>
					{#if select.hints?.[select.value]}
						<p class="muted small hint" data-testid="confirm-hint">{select.hints[select.value]}</p>
					{/if}
				</div>
			{/if}
		{/each}
		{#snippet footer()}
			<button type="button" class="btn" disabled={store.confirmBusy} onclick={() => store.resolveConfirm(false)}>{request.cancelLabel ?? t('action.cancel')}</button>
			<button
				type="button"
				class="btn btn-danger"
				data-autofocus
				disabled={store.confirmBusy || (request.textEntry !== undefined && request.textEntry.value !== request.textEntry.expectedValue)}
				aria-busy={store.confirmBusy}
				onclick={() => store.resolveConfirm(true)}
			>
				{request.confirmLabel}
			</button>
		{/snippet}
	</Modal>
{/if}

<style>
	.message {
		white-space: pre-line;
	}

	.hint {
		margin: var(--space-xs, 4px) 0 0;
		overflow-wrap: anywhere;
	}

	.choice {
		margin-top: var(--space-md);
	}

	.icon {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 34px;
		height: 34px;
		border-radius: var(--radius-md);
		background: var(--danger-soft);
		color: var(--danger);
		font-size: 18px;
	}
</style>
