<script lang="ts">
	import { Briefcase, Compass, FileCheck, Megaphone, Palette, Radar } from 'lucide-svelte';
	import { DIVISION_META, type DivisionId } from '#lib/format.ts';

	interface Props {
		division: DivisionId;
		size?: 'xs' | 'sm' | 'md' | 'lg';
		badge?: boolean;
		class?: string;
	}

	let { division, size = 'md', badge = false, class: extraClass = '' }: Props = $props();

	const meta = $derived(DIVISION_META[division]);
	const iconSize = $derived(
		size === 'xs' ? 'h-3 w-3' : size === 'sm' ? 'h-3.5 w-3.5' : size === 'lg' ? 'h-5 w-5' : 'h-4 w-4'
	);
	const boxSize = $derived(
		size === 'xs'
			? 'h-5 w-5 rounded-md'
			: size === 'sm'
				? 'h-6 w-6 rounded-lg'
				: size === 'lg'
					? 'h-10 w-10 rounded-xl'
					: 'h-8 w-8 rounded-lg'
	);
</script>

{#if badge}
	<span
		class="inline-flex items-center justify-center shrink-0 border {boxSize} {extraClass}"
		style="background-color: {meta.badgeBg}; color: {meta.badgeText}; border-color: {meta.badgeBorder};"
		title={meta.label}
		aria-label={meta.label}
	>
		{#if division === 'workers'}
			<Briefcase class={iconSize} />
		{:else if division === 'qa'}
			<FileCheck class={iconSize} />
		{:else if division === 'scout'}
			<Radar class={iconSize} />
		{:else if division === 'designer'}
			<Palette class={iconSize} />
		{:else if division === 'researcher'}
			<Compass class={iconSize} />
		{:else}
			<Megaphone class={iconSize} />
		{/if}
	</span>
{:else if division === 'workers'}
	<Briefcase class="{iconSize} shrink-0 {extraClass}" />
{:else if division === 'qa'}
	<FileCheck class="{iconSize} shrink-0 {extraClass}" />
{:else if division === 'scout'}
	<Radar class="{iconSize} shrink-0 {extraClass}" />
{:else if division === 'designer'}
	<Palette class="{iconSize} shrink-0 {extraClass}" />
{:else if division === 'researcher'}
	<Compass class="{iconSize} shrink-0 {extraClass}" />
{:else}
	<Megaphone class="{iconSize} shrink-0 {extraClass}" />
{/if}
