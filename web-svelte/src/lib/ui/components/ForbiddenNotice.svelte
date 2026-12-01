<script lang="ts">
	import { t } from '#lib/i18n/index.svelte';
	import { paths } from '../paths';
</script>

<div class="page">
	<section class="card forbidden" role="alert">
		<h1 class="section-title">{t('forbidden.title')}</h1>
		<p class="muted">{t('forbidden.message')}</p>
		<a class="btn" href={paths.home}>{t('error.go_home')}</a>
	</section>
</div>

<style>
	.forbidden {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: var(--space-sm);
	}

	p {
		margin: 0;
	}
</style>
