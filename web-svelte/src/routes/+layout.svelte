<script lang="ts">
	import '#lib/ui/theme.css';
	import favicon from '#lib/assets/favicon.svg';
	import { beforeNavigate, goto } from '$app/navigation';
	import { page } from '$app/state';
	import type { LayoutProps } from './$types';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '#lib/ui/app.svelte';
	import { paths } from '#lib/ui/paths';
	import { afterOverlays, followOverlayHistory, interceptNavigation } from '#lib/ui/overlay-browser.svelte';
	import { routeGuard } from '#lib/ui/route-guard';
	import ChangePasswordView from '#lib/ui/views/ChangePasswordView.svelte';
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
	// The system Back button closes the overlay on top, and a navigation closes every overlay.
	followOverlayHistory();

	const onLogin = $derived(page.url.pathname === paths.login);
	const onSetup = $derived(page.url.pathname === paths.setup);

	$effect(() => {
		document.documentElement.dataset.theme = store.ownSettings.theme;
	});

	/** The route the guard last looked at: opening an admin page switches to Administration only when navigating to it, not when the context changes under it. */
	let guardedPath = '';

	// One routing rule (route-guard.ts): signed-out users see login or the first-run setup; Administration never shows business pages.
	$effect(() => {
		if (!store.ready) return;
		if (store.signedIn && (onLogin || onSetup)) {
			const landing = store.takeLanding();
			afterOverlays(() => void goto(landing, { replaceState: true }));
			return;
		}
		// A pending password change blocks everything: the blocking screen replaces the app.
		if (store.signedIn && store.mustChangePassword) return;
		const guard = routeGuard({
			signedIn: store.signedIn,
			needsSetup: store.needsSetup,
			context: store.context,
			canAdmin: store.isAdmin,
			pathname: page.url.pathname
		});
		const arrived = page.url.pathname !== guardedPath;
		guardedPath = page.url.pathname;
		if (guard.kind === 'redirect') {
			const to = guard.to;
			afterOverlays(() => void goto(to, { replaceState: true }));
		}
		else if (guard.kind === 'enter-admin' && arrived) store.switchContext('admin', page.url.pathname);
	});

	// Leaving the editor with unsaved changes asks first (closing the tab too).
	beforeNavigate((navigation) => {
		// Overlays first: they are taken away (history entries included) and the navigation starts again.
		if (interceptNavigation(navigation, () => store.closeDialogs())) return;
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
{:else if !store.ready && store.restoreError}
	<div class="boot" role="alert">
		<p>{t('app.restore_failed')}</p>
		<p class="muted">{store.restoreError}</p>
		<div class="boot-actions">
			<button type="button" class="btn btn-primary" onclick={() => void store.retryRestore()}>{t('action.retry')}</button>
			<button type="button" class="btn" onclick={() => void store.abandonRestore()}>{t('app.restore_signin')}</button>
		</div>
	</div>
{:else if !store.ready}
	<div class="boot muted">{t('app.name')}…</div>
{:else if onLogin || onSetup || !store.signedIn}
	{@render children()}
{:else if store.mustChangePassword}
	<ChangePasswordView />
{:else}
	<Shell>{@render children()}</Shell>
	<!-- A confirmation shows on top of whatever is open: what is underneath stays mounted with its state. -->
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

{#if store.signedIn && !store.mustChangePassword}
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
		flex-direction: column;
		gap: 0.75rem;
		padding: 1rem;
		text-align: center;
	}

	.boot p {
		margin: 0;
	}

	.boot-actions {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
		justify-content: center;
	}
</style>
