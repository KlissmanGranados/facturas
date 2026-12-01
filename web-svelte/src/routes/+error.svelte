<script lang="ts">
	import { page } from '$app/state';
	import { t } from '#lib/i18n/index.svelte';
	import { paths } from '#lib/ui/paths';

	const notFound = $derived(page.status === 404);
</script>

<svelte:head>
	<title>{notFound ? t('error.not_found_title') : t('error.generic_title')} · {t('app.name')}</title>
</svelte:head>

<div class="page">
	<section class="card error-page">
		<h1 class="section-title">{notFound ? t('error.not_found_title') : t('error.generic_title')}</h1>
		<p class="muted">{notFound ? t('error.not_found_message') : t('error.generic_message')}</p>
		<a class="btn btn-primary" href={paths.home}>{t('error.go_home')}</a>
	</section>
</div>

<style>
	.error-page {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: var(--space-sm);
		max-width: 520px;
		margin: var(--space-lg) auto;
	}

	p {
		margin: 0;
	}
</style>
