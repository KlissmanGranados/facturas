<script lang="ts">
	import Icon from './Icon.svelte';
	import { t } from '#lib/i18n/index.svelte';

	interface Props {
		/** What failed to load; a generic sentence by default. */
		message?: string;
		/** Headline; the generic load-failure one by default. */
		title?: string;
		onretry: () => void;
	}

	let { message = '', title = '', onretry }: Props = $props();
</script>

<div class="empty-state error-state" role="alert">
	<span class="icon" aria-hidden="true"><Icon name="error" /></span>
	<span class="title">{title || t('error.load_title')}</span>
	<span>{message || t('error.load_message')}</span>
	<div class="action">
		<button type="button" class="btn" onclick={onretry}>{t('action.retry')}</button>
	</div>
</div>

<style>
	.action {
		margin-top: var(--space-sm);
	}

	.error-state .icon {
		color: var(--danger);
	}
</style>
