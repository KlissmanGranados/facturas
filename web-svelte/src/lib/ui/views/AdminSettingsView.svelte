<script lang="ts">
	import { t } from '#lib/i18n/index.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import SecuritySection from './SecuritySection.svelte';
</script>

<!-- Administration has no business settings: only the administrator's own security. -->
<div class="page">
	<PageHeader title={t('nav.settings')} subtitle={t('settings.admin_subtitle')} />
	<SecuritySection />
</div>
