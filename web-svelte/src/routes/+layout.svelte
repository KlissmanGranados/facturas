<script lang="ts">
	import '#lib/ui/theme.css';
	import favicon from '#lib/assets/favicon.svg';
	import { beforeNavigate, goto } from '$app/navigation';
	import { page } from '$app/state';
	import type { LayoutProps } from './$types';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '#lib/ui/app.svelte';
	import { paths } from '#lib/ui/paths';
	import ConfirmDialog from '#lib/ui/components/ConfirmDialog.svelte';
	import ExpiryDialog from '#lib/ui/components/ExpiryDialog.svelte';
	import PasskeyOffer from '#lib/ui/components/PasskeyOffer.svelte';
	import PageSkeleton from '#lib/ui/components/PageSkeleton.svelte';
	import Shell from '#lib/ui/components/Shell.svelte';
	import Toasts from '#lib/ui/components/Toasts.svelte';
	import ClientFormModal from '#lib/ui/views/ClientFormModal.svelte';
	import RecurringFormModal from '#lib/ui/views/RecurringFormModal.svelte';
	import RecurringPanel from '#lib/ui/views/RecurringPanel.svelte';
	import InvoiceDetailModal from '#lib/ui/views/InvoiceDetailModal.svelte';
	import TaxFormModal from '#lib/ui/views/TaxFormModal.svelte';
	import WithholdingFormModal from '#lib/ui/views/WithholdingFormModal.svelte';

	let { children }: LayoutProps = $props();
	const store = app();

	void store.restore();

	const onLogin = $derived(page.url.pathname === paths.login);

	$effect(() => {
		document.documentElement.dataset.theme = store.ownSettings.theme;
	});

	// Signed-out users only see the login page; signed-in ones never do.
	$effect(() => {
		if (!store.ready) return;
		if (!store.signedIn && !onLogin) void goto(paths.login, { replaceState: true });
		else if (store.signedIn && onLogin) void goto(store.takeLanding(), { replaceState: true });
	});

	// Leaving the editor with unsaved changes asks first (closing the tab too).
	beforeNavigate((navigation) => {
		const leavingEditor = page.url.pathname === paths.editor && navigation.to?.url.pathname !== paths.editor;
		if (!store.signedIn || !leavingEditor || !store.editor.isDirty || store.confirmRequest) return;
		if (navigation.type === 'leave') {
			navigation.cancel();
			return;
		}
		const target = navigation.to?.url;
		navigation.cancel();
		if (target) store.askDiscard(() => goto(target));
	});
</script>

<svelte:head>
	<link rel="icon" href={favicon} />
	<title>{t('app.name')}</title>
</svelte:head>

{#if !store.ready && store.restoring}
	<PageSkeleton />
{:else if !store.ready}
	<div class="boot muted">{t('app.name')}…</div>
{:else if onLogin || !store.signedIn}
	{@render children()}
{:else}
	<Shell>{@render children()}</Shell>
	{#if !store.confirmRequest}
		{#if store.clientForm}
			<ClientFormModal />
		{:else if store.taxForm}
			<TaxFormModal />
		{:else if store.withholdingForm}
			<WithholdingFormModal />
		{:else if store.recurringForm}
			<RecurringFormModal />
		{:else if store.detail}
			<InvoiceDetailModal />
		{:else if store.recurringPanel}
			<RecurringPanel />
		{/if}
	{/if}
{/if}

{#if store.signedIn}
	<PasskeyOffer />
{/if}
<ConfirmDialog />
<ExpiryDialog />
<Toasts />

<style>
	.boot {
		display: flex;
		align-items: center;
		justify-content: center;
		min-height: 100vh;
	}
</style>
