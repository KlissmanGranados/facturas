<script lang="ts">
	import { onMount } from 'svelte';
	import { toAppError } from '#lib/application/errors';
	import { deviceName } from '#lib/application/passkeys';
	import { PASSKEY_NAME_MAX, type Passkey } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import Modal from '../components/Modal.svelte';
	import TextField from '../components/TextField.svelte';
	import { focusFirstInvalid, shortDate, type FieldErrors } from './parts/forms';

	const FORM_ID = 'passkey-form';

	const store = app();
	const supported = store.passkeys.authenticator.isSupported();

	let passkeys = $state<Passkey[]>([]);
	let loadError = $state<string | null>(null);
	let busy = $state(false);

	let adding = $state(false);
	let password = $state('');
	let name = $state('');
	let errors = $state<FieldErrors>({});
	let formError = $state<string | null>(null);

	async function load() {
		const result = await store.attempt(store.passkeys.list());
		if ('error' in result) {
			loadError = result.error;
			return;
		}
		loadError = null;
		passkeys = result.value;
	}

	function syncHasPasskeys() {
		if (store.user && store.user.hasPasskeys !== passkeys.length > 0) store.applyUser({ ...store.user, hasPasskeys: passkeys.length > 0 });
	}

	function openAdd() {
		password = '';
		name = deviceName(navigator.userAgent);
		errors = {};
		formError = null;
		adding = true;
	}

	function closeAdd() {
		adding = false;
		password = '';
	}

	async function add(event: SubmitEvent) {
		event.preventDefault();
		if (busy) return;
		errors = {};
		formError = null;
		if (password === '') errors.password = t('form.field_required');
		if (name.trim() === '') errors.name = t('form.field_required');
		if (Object.keys(errors).length > 0) {
			await focusFirstInvalid(document.getElementById(FORM_ID));
			return;
		}
		busy = true;
		try {
			const created = await store.passkeys.register(password, name);
			closeAdd();
			passkeys = [...passkeys, created];
			syncHasPasskeys();
			if (store.user) store.passkeyHint.set(store.user.username);
			store.toastOk(t('passkeys.added', { name: created.name }));
		} catch (error) {
			const appError = toAppError(error);
			if (appError.isCancelled) return; // The user dismissed the browser prompt: stay silent.
			const text = store.fail(appError);
			if (text === null) return;
			if (appError.hasCode('passkey.password_invalid')) {
				errors.password = text;
				await focusFirstInvalid(document.getElementById(FORM_ID));
			} else if (appError.hasCode('passkey.name_invalid')) {
				errors.name = text;
				await focusFirstInvalid(document.getElementById(FORM_ID));
			} else formError = text;
		} finally {
			busy = false;
		}
	}

	function askDelete(passkey: Passkey) {
		store.confirm({
			title: t('passkeys.delete_title'),
			message: t('passkeys.delete_message', { name: passkey.name }),
			confirmLabel: t('action.delete'),
			onConfirm: async () => {
				const result = await store.attempt(store.passkeys.remove(passkey.id));
				if ('error' in result) {
					if (result.error) store.toastError(result.error);
					return;
				}
				passkeys = passkeys.filter((item) => item.id !== passkey.id);
				syncHasPasskeys();
				// Without passkeys the device must not keep offering one at sign-in.
				if (passkeys.length === 0 && store.user) store.passkeyHint.clearFor(store.user.username);
				store.toastOk(t('passkeys.deleted'));
			}
		});
	}

	let loaded = $state(false);

	onMount(() => {
		if (supported) void load().then(() => (loaded = true));
	});

	// «Enable» of the post-login offer opens the add dialog once, also when Settings is already open.
	$effect(() => {
		if (!supported || !loaded || !store.passkeyAddRequested) return;
		store.passkeyAddRequested = false;
		openAdd();
	});
</script>

{#if supported}
	<h3 class="sub">{t('passkeys.title')}</h3>
	<p class="muted">{t('passkeys.hint')}</p>
	{#if passkeys.length === 0}
		<p class="muted" data-testid="passkeys-empty">{t('passkeys.empty')}</p>
	{:else}
		<ul class="list" data-testid="passkeys-list">
			{#each passkeys as passkey (passkey.id)}
				<li class="item" data-testid="passkey-item">
					<div class="info">
						<strong class="name">{passkey.name}</strong>
						<span class="muted small">{t('passkeys.created', { date: shortDate(passkey.createdAt) })}</span>
						<span class="muted small">{passkey.lastUsedAt ? t('passkeys.last_used', { date: shortDate(passkey.lastUsedAt) }) : t('passkeys.never_used')}</span>
					</div>
					<button type="button" class="btn btn-danger" aria-label={t('passkeys.delete', { name: passkey.name })} onclick={() => askDelete(passkey)}>{t('action.delete')}</button>
				</li>
			{/each}
		</ul>
	{/if}
	<div>
		<button type="button" class="btn btn-primary" data-testid="passkey-add" onclick={openAdd}>{t('passkeys.add')}</button>
	</div>
	{#if loadError}
		<div class="alert" role="alert">{loadError}</div>
	{/if}

	{#if adding && !store.confirmRequest}
		<Modal title={t('passkeys.add_title')} width={460} onclose={closeAdd}>
			<form id={FORM_ID} class="stack" novalidate onsubmit={add}>
				<p class="muted">{t('passkeys.add_hint')}</p>
				<!-- svelte-ignore a11y_autofocus -->
				<TextField label={t('login.password')} bind:value={password} bind:error={errors.password} type="password" autocomplete="current-password" required autofocus />
				<TextField label={t('passkeys.name')} bind:value={name} bind:error={errors.name} maxlength={PASSKEY_NAME_MAX} autocomplete="off" required />
				{#if formError}
					<div class="alert" role="alert">{formError}</div>
				{/if}
			</form>
			{#snippet footer()}
				<button type="button" class="btn" onclick={closeAdd}>{t('action.cancel')}</button>
				<button type="submit" form={FORM_ID} class="btn btn-primary" data-testid="passkey-continue" disabled={busy}>{t('passkeys.continue')}</button>
			{/snippet}
		</Modal>
	{/if}
{/if}

<style>
	p {
		margin: 0;
	}

	.sub {
		font-size: 15px;
		margin: var(--space-sm) 0 0;
	}

	.list {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-sm);
	}

	.item {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-sm);
		padding: var(--space-sm) var(--space-md);
		border: 1px solid var(--border, rgba(127, 127, 127, 0.3));
		border-radius: var(--radius-md);
	}

	.info {
		display: flex;
		flex-direction: column;
		gap: 2px;
		min-width: 0;
	}

	.name {
		overflow-wrap: anywhere;
	}

	.small {
		font-size: 13px;
	}

	.item .btn {
		flex: none;
		min-height: 44px;
	}
</style>
