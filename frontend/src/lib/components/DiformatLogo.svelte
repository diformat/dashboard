<script lang="ts">
	interface Props {
		variant?: 'mark' | 'full';
		size?: 'sm' | 'md' | 'lg';
		invert?: boolean;
	}

	let { variant = 'full', size = 'md', invert = false }: Props = $props();

	const markHeight = $derived(size === 'sm' ? 24 : size === 'lg' ? 40 : 30);
	const textClass = $derived(
		size === 'sm'
			? 'text-[17px]'
			: size === 'lg'
				? 'text-[28px]'
				: 'text-[21px]'
	);
</script>

<span class="inline-flex items-center gap-2.5 select-none">
	<!-- Faithful Archival Folder / Binder Spine "di" logo mark -->
	<svg
		height={markHeight}
		viewBox="0 0 64 50"
		fill="none"
		xmlns="http://www.w3.org/2000/svg"
		aria-hidden="true"
		class="shrink-0"
	>
		<!-- Rounded geometric "d" -->
		<path
			d="M27 5H34V44H27V40.8C24.4 43.4 20.9 44.8 16.8 44.8C8.3 44.8 2 38.6 2 29.8C2 21 8.3 14.8 16.8 14.8C20.9 14.8 24.4 16.2 27 18.8V5ZM18.4 22.1C13.8 22.1 10.6 25.3 10.6 29.8C10.6 34.3 13.8 37.5 18.4 37.5C23 37.5 26.2 34.3 26.2 29.8C26.2 25.3 23 22.1 18.4 22.1Z"
			class={invert ? 'fill-white' : 'fill-[#111827] dark:fill-white'}
		/>
		<!-- Slanted Binder Spine "i" with 2 transparent horizontal notches -->
		<g transform="rotate(-11 49 25)">
			<rect x="42.5" y="4" width="12.5" height="9" rx="2.2" fill="#F59E0B" />
			<rect x="42.5" y="16.5" width="12.5" height="17" rx="1.8" fill="#F59E0B" />
			<rect x="42.5" y="37" width="12.5" height="7.5" rx="2.2" fill="#F59E0B" />
		</g>
	</svg>

	{#if variant === 'full'}
		<span class="font-extrabold tracking-[-0.03em] leading-none {textClass}">
			<span class={invert ? 'text-white' : 'text-[#111827] dark:text-white'}>diformat</span><span class="text-[#D97706] dark:text-[#F59E0B]">.id</span>
		</span>
	{/if}
</span>
