<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { newUser, ROLES } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { roleLabel } from '../labels';
	import { paths } from '../paths';
	import DataList, { type Column } from '../components/DataList.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import TextField from '../components/TextField.svelte';
	import { shortDate } from './parts/forms';

	const store = app();
	type AppUser = (typeof store.users.list)[number];
	let busy = $state(false);

	// Only administrators manage users; anyone else goes back home.
	$effect(() => {
		if (!store.isAdmin) void goto(paths.home, { replaceState: true });
		else untrack(() => void store.loadUsers());
	});

	const columns: Column<AppUser>[] = [
		{ id: 'username', label: t('login.username'), cell: username, primary: true },
		{ id: 'name', label: t('users.col_name'), cell: displayName },
		{ id: 'role', label: t('users.col_role'), cell: role },
		{ id: 'created', label: t('users.col_created'), cell: created }
	];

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
{#snippet role(user: AppUser)}<span class="badge" class:accent={user.role === 'admin'}>{roleLabel(user.role)}</span>{/snippet}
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
			<DataList rows={store.users.list} key={(user) => user.id} {columns} />
		</section>
	</div>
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

	.strong {
		font-weight: 600;
	}
</style>
