<script lang="ts">
	import { isPlausibleEmail, type SystemMailDraft, type SystemMailSecret } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import Modal from '../components/Modal.svelte';
	import TextField from '../components/TextField.svelte';

	interface Props {
		/** The form's current values: the test uses them without saving. */
		draft: SystemMailDraft;
		secret: SystemMailSecret;
		onclose: () => void;
	}

	let { draft, secret, onclose }: Props = $props();

	const store = app();
	let to = $state('');
	let error = $state<string | undefined>();
	let failure = $state<string | null>(null);
	let busy = $state(false);

	async function send(event?: SubmitEvent) {
		event?.preventDefault();
		if (busy) return;
		if (!isPlausibleEmail(to.trim())) {
			error = t('system_mail.test_to_invalid');
			return;
		}
		busy = true;
		const result = await store.attempt(store.systemMailService.test(to, $state.snapshot(draft), $state.snapshot(secret)));
		busy = false;
		if ('error' in result) {
			failure = result.error;
			return;
		}
		store.toastOk(t('toast.system_mail_test_sent', { to: to.trim() }));
		onclose();
	}
</script>

<Modal title={t('system_mail.test_title')} width={480} {onclose}>
	<form id="system-mail-test-form" class="stack" novalidate onsubmit={send} data-testid="system-mail-test">
		<p class="muted">{t('system_mail.test_hint')}</p>
		<TextField label={t('smtp.test_to')} type="email" bind:value={to} bind:error placeholder={t('smtp.test_to_hint')} autocomplete="off" required />
		{#if failure}
			<div class="alert" role="alert">{failure}</div>
		{/if}
	</form>
	{#snippet footer()}
		<button type="submit" form="system-mail-test-form" class="btn btn-primary" disabled={busy}>{t('smtp.test')}</button>
		<button type="button" class="btn" onclick={onclose}>{t('action.cancel')}</button>
	{/snippet}
</Modal>

<style>
	p {
		margin: 0;
	}
</style>
