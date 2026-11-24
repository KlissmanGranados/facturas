<script lang="ts">
	interface Props {
		icon: string;
		title: string;
		message?: string;
	}

	let { icon, title, message = '' }: Props = $props();
</script>

<div class="empty-state">
	<span class="icon" aria-hidden="true">{icon}</span>
	<span class="title">{title}</span>
	{#if message}<span>{message}</span>{/if}
</div>
