<script lang="ts">
	import { accountId, recipientsValid, type MailSender } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import Modal from '../components/Modal.svelte';
	import RecipientsField from '../components/RecipientsField.svelte';
	import TextField from '../components/TextField.svelte';

	interface Props {
		sender: MailSender;
		onclose: () => void;
	}

	let { sender, onclose }: Props = $props();

	const store = app();
	let to = $state('');
	let subject = $state('');
	let body = $state('');
	let cc = $state<string[]>([]);
	let bcc = $state<string[]>([]);
	let busy = $state(false);
	const recipientsOk = $derived(recipientsValid(cc.join(' ')) && recipientsValid(bcc.join(' ')));

	async function send() {
		const account = store.account && store.canWrite ? accountId(store.account) : null;
		if (account === null || busy || !recipientsOk) return;
		busy = true;
		const result = await store.attempt(store.api.sendMailSenderTest(account, sender.id, { to, subject, body, cc, bcc }));
		busy = false;
		if ('error' in result) return;
		store.toastOk(t('toast.smtp_test_sent'));
		onclose();
	}
</script>

<Modal title={t('mail_senders.test_title', { name: sender.name })} width={640} {onclose}>
	<div class="stack" data-testid="mail-sender-test">
		<div class="grid-2">
			<TextField label={t('smtp.test_to')} type="email" bind:value={to} placeholder={t('smtp.test_to_hint')} autocomplete="off" />
			<TextField label={t('smtp.test_subject')} bind:value={subject} placeholder={t('smtp.test_subject_hint')} maxlength={200} autocomplete="off" />
		</div>
		<div class="grid-2">
			<RecipientsField label={t('recipients.cc')} bind:value={cc} />
			<RecipientsField label={t('recipients.bcc')} bind:value={bcc} />
		</div>
		<div class="field">
			<label class="field-label" for="smtp-test-body">{t('smtp.test_body')}</label>
			<textarea id="smtp-test-body" class="textarea" rows="4" maxlength="10000" bind:value={body} placeholder={t('smtp.test_body_hint')}></textarea>
		</div>
	</div>
	{#snippet footer()}
		<button type="button" class="btn btn-primary" disabled={busy || !recipientsOk} onclick={send}>{t('smtp.test')}</button>
		<button type="button" class="btn" onclick={onclose}>{t('action.cancel')}</button>
	{/snippet}
</Modal>
