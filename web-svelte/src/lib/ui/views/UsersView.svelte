<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { untrack } from 'svelte';
	import { isPureAdmin, newUser, ROLES, type User } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app, pendingKey } from '../app.svelte';
	import { roleLabel } from '../labels';
	import DataList, { type Column } from '../components/DataList.svelte';
	import ForbiddenNotice from '../components/ForbiddenNotice.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import TextField from '../components/TextField.svelte';
	import UserPasswordModal from './UserPasswordModal.svelte';
	import { shortDate } from './parts/forms';

	const store = app();
	type AppUser = User;
	let busy = $state(false);
	/** The user whose password the admin is setting. */
	let passwordFor = $state<User | null>(null);

	// Only administrators manage users; anyone else sees a notice.
	$effect(() => {
		if (store.isAdmin) untrack(() => void store.loadUsers());
	});

	const columns: Column<AppUser>[] = $derived([
		{ id: 'username', label: t('login.username'), cell: username, primary: true },
		{ id: 'name', label: t('users.col_name'), cell: displayName },
		{ id: 'role', label: t('users.col_role'), cell: role },
		{ id: 'status', label: t('users.col_status'), cell: status },
		{ id: 'created', label: t('users.col_created'), cell: created, hideOnMobile: true }
	]);

	const isSelf = (user: AppUser) => user.id === store.user?.id;

	/** Runs one admin action on a user and shows the server's copy; failures (last admin, self) arrive as a toast. */
	async function change(work: Promise<User>, done: string, user: AppUser) {
		const updated = await store.take(work);
		if (!updated) return;
		store.applyListedUser(updated);
		store.toastOk(t(done, { name: user.username }));
	}

	function toggleDisabled(user: AppUser) {
		if (user.disabled) return void store.runOnce(pendingKey.action('user-reactivate', user.id), () => change(store.userService.setDisabled(user.id, false), 'toast.user_reactivated', user));
		store.confirm({
			title: t('users.deactivate_title'),
			message: t('users.deactivate_message', { name: user.username }),
			confirmLabel: t('users.deactivate'),
			onConfirm: () => change(store.userService.setDisabled(user.id, true), 'toast.user_deactivated', user)
		});
	}

	function toggleAdmin(user: AppUser) {
		const grant = !user.adminGranted;
		store.confirm({
			title: t(grant ? 'users.grant_admin_title' : 'users.revoke_admin_title'),
			message: t(grant ? 'users.grant_admin_message' : 'users.revoke_admin_message', { name: user.username }),
			confirmLabel: t(grant ? 'users.grant_admin' : 'users.revoke_admin'),
			onConfirm: () => change(store.userService.setAdmin(user.id, grant), grant ? 'toast.user_admin_granted' : 'toast.user_admin_revoked', user)
		});
	}

	async function create() {
		if (busy) return;
		busy = true;
		try {
			const user = await store.userService.create($state.snapshot(store.users.form));
			store.users.form = newUser();
			store.users.error = null;
			store.toastOk(t('toast.user_created', { name: user.username }));
			await store.loadUsers();
		} catch (error) {
			const text = store.fail(error);
			if (text) store.users.error = text;
		} finally {
			busy = false;
		}
	}
</script>

{#snippet username(user: AppUser)}<span class="strong">{user.username}</span>{/snippet}
{#snippet displayName(user: AppUser)}{user.displayName}{/snippet}
{#snippet role(user: AppUser)}
	<span class="badges">
		<span class="badge" class:accent={user.role === 'admin'} data-testid="user-role">{user.role === 'admin' ? roleLabel(user.role) : user.adminGranted ? t('users.role_admin_granted') : roleLabel(user.role)}</span>
		{#if isSelf(user)}<span class="badge">{t('users.you')}</span>{/if}
	</span>
{/snippet}
{#snippet status(user: AppUser)}
	<span class="badges">
		<span class="badge" class:success={!user.disabled} class:warning={user.disabled} data-testid="user-status">{t(user.disabled ? 'users.status_disabled' : 'users.status_active')}</span>
		{#if user.mustChangePassword}<span class="badge warning" data-testid="user-must-change">{t('users.must_change')}</span>{/if}
	</span>
{/snippet}
{#snippet userActions(user: AppUser)}
	{#if !isSelf(user)}
		<div class="actions">
			<button
				type="button"
				class="btn"
				data-testid="user-toggle-disabled"
				disabled={store.isPending(pendingKey.action('user-reactivate', user.id))}
				aria-busy={store.isPending(pendingKey.action('user-reactivate', user.id))}
				onclick={() => toggleDisabled(user)}
			>{t(user.disabled ? 'users.reactivate' : 'users.deactivate')}</button>
			<button type="button" class="btn" data-testid="user-set-password" onclick={() => (passwordFor = user)}>{t('users.set_password')}</button>
			{#if !isPureAdmin(user)}
				<button type="button" class="btn" data-testid="user-toggle-admin" onclick={() => toggleAdmin(user)}>{t(user.adminGranted ? 'users.revoke_admin' : 'users.grant_admin')}</button>
			{/if}
		</div>
	{/if}
{/snippet}
{#snippet created(user: AppUser)}<span class="muted">{shortDate(user.createdAt)}</span>{/snippet}

{#if store.isAdmin}
	<div class="page">
		<PageHeader title={t('nav.users')} subtitle={t('users.subtitle')} />

		<section class="card">
			<h2 class="section-title">{t('users.new')}</h2>
			<p class="muted">{t('users.new_hint')}</p>
			<div class="fields">
				<TextField label={t('login.username')} bind:value={store.users.form.username} placeholder={t('users.username_hint')} autocomplete="off" required />
				<TextField label={t('users.col_name')} bind:value={store.users.form.displayName} placeholder={t('users.display_name_hint')} required />
				<TextField label={t('login.password')} type="password" bind:value={store.users.form.password} autocomplete="new-password" required />
				<div class="field">
					<label class="field-label" for="user-role">{t('users.col_role')}<span class="required" aria-hidden="true">*</span></label>
					<select id="user-role" class="select" bind:value={store.users.form.role}>
						{#each ROLES as role (role)}
							<option value={role}>{roleLabel(role)}</option>
						{/each}
					</select>
				</div>
			</div>
			<p class="muted hint">{t('users.password_hint')}</p>
			{#if store.users.error}
				<div class="alert" role="alert">{store.users.error}</div>
			{/if}
			<button type="button" class="btn btn-primary create" disabled={busy} onclick={create}><Icon name="add" /> {t('users.create')}</button>
		</section>

		<section class="card">
			<div class="row">
				<h2 class="section-title">{t('users.list')}</h2>
				<span class="badge accent">{store.users.list.length}</span>
			</div>
			<DataList rows={store.users.list} key={(user) => user.id} {columns} actions={userActions} />
		</section>
	</div>
	{#if passwordFor}
		<UserPasswordModal user={passwordFor} onclose={() => (passwordFor = null)} />
	{/if}
{:else}
	<ForbiddenNotice />
{/if}

<style>
	p {
		margin: 0 0 var(--space-sm);
	}

	.fields {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(220px, 100%), 260px));
		gap: var(--space-sm) var(--space-md);
		margin: var(--space-sm) 0;
	}

	.hint {
		font-size: 12.5px;
	}

	.create {
		margin-top: var(--space-sm);
	}

	.badges,
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-xs, 6px);
	}

	.strong {
		font-weight: 600;
	}
</style>
