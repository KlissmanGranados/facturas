<script lang="ts">
	import { iconPaths, type IconName } from './icon-paths';

	interface Props {
		name: IconName;
		/** CSS size of the square icon. */
		size?: string;
		/** Accessible name; the icon is decorative (aria-hidden) without it. */
		label?: string;
	}

	let { name, size = '1em', label }: Props = $props();
</script>

<svg
	class="icon-svg"
	xmlns="http://www.w3.org/2000/svg"
	width={size}
	height={size}
	viewBox="0 0 24 24"
	fill="none"
	stroke="currentColor"
	stroke-width="2"
	stroke-linecap="round"
	stroke-linejoin="round"
	aria-hidden={label ? undefined : 'true'}
	role={label ? 'img' : undefined}
	aria-label={label}
	focusable="false"
>
	{@html iconPaths[name]}
</svg>

<style>
	.icon-svg {
		display: inline-block;
		flex: none;
		vertical-align: -0.14em;
	}
</style>
