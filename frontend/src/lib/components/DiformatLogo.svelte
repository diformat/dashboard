<script lang="ts">
	interface Props {
		variant?: 'mark' | 'full' | 'ig-avatar';
		size?: 'xs' | 'sm' | 'md' | 'lg';
		invert?: boolean;
	}

	let { variant = 'full', size = 'md', invert = false }: Props = $props();

	const markHeight = $derived(size === 'xs' ? 18 : size === 'sm' ? 24 : size === 'lg' ? 40 : 30);
	const textClass = $derived(
		size === 'xs' ? 'text-[14px]' : size === 'sm' ? 'text-[17px]' : size === 'lg' ? 'text-[28px]' : 'text-[21px]'
	);
	const avatarSize = $derived(size === 'xs' ? 'h-7 w-7' : size === 'sm' ? 'h-8 w-8' : size === 'lg' ? 'h-12 w-12' : 'h-10 w-10');
</script>

{#if variant === 'ig-avatar'}
	<span
		class="inline-flex items-center justify-center rounded-full bg-[#2563EB] shrink-0 select-none shadow-xs {avatarSize}"
		aria-hidden="true"
	>
		<svg viewBox="0 0 64 56" fill="none" xmlns="http://www.w3.org/2000/svg" class="w-[70%] h-[70%]">
			<path
				d="M27 6H34V47H27V43.4C24.5 46.2 21.1 47.7 17 47.7C8.8 47.7 3 41.4 3 32.6C3 23.8 8.8 17.5 17 17.5C21.1 17.5 24.5 19 27 21.8V6ZM18.6 24.9C14.1 24.9 11 28 11 32.6C11 37.2 14.1 40.3 18.6 40.3C23.1 40.3 26.2 37.2 26.2 32.6C26.2 28 23.1 24.9 18.6 24.9Z"
				fill="#FFFFFF"
			/>
			<g transform="rotate(-11.3 46.5 27)">
				<path d="M39.5 6H48.2L55.5 13.3V47H39.5V6Z" fill="#FEF08A" />
				<path d="M48.2 6V13.3H55.5L48.2 6Z" fill="#FEF9C3" />
			</g>
		</svg>
	</span>
{:else}
	<span class="inline-flex items-center {size === 'xs' ? 'gap-1.5' : 'gap-2.5'} select-none">
		<!-- Official Cobalt Fold vector mark: chunky "d" + 11.3° tilted document bar with dog-ear fold -->
		<svg
			height={markHeight}
			viewBox="0 0 64 54"
			fill="none"
			xmlns="http://www.w3.org/2000/svg"
			aria-hidden="true"
			class="shrink-0"
		>
			<path
				d="M27 6H34V47H27V43.4C24.5 46.2 21.1 47.7 17 47.7C8.8 47.7 3 41.4 3 32.6C3 23.8 8.8 17.5 17 17.5C21.1 17.5 24.5 19 27 21.8V6ZM18.6 24.9C14.1 24.9 11 28 11 32.6C11 37.2 14.1 40.3 18.6 40.3C23.1 40.3 26.2 37.2 26.2 32.6C26.2 28 23.1 24.9 18.6 24.9Z"
				class={invert ? 'fill-white' : 'fill-[#0F172A] dark:fill-white'}
			/>
			<g transform="rotate(-11.3 46.5 27)">
				<path d="M39.5 6H48.2L55.5 13.3V47H39.5V6Z" fill="#2563EB" />
				<path d="M48.2 6V13.3H55.5L48.2 6Z" fill="#93C5FD" />
			</g>
		</svg>

		{#if variant === 'full'}
			<span class="font-extrabold tracking-[-0.03em] leading-none {textClass}">
				<span class={invert ? 'text-white' : 'text-[#0F172A] dark:text-white'}>diformat</span><span class="text-[#2563EB]">.id</span>
			</span>
		{/if}
	</span>
{/if}
