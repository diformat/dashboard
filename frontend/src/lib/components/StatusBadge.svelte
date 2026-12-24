<script lang="ts">
	import type { CarouselStatus } from '#lib/types.ts';

	interface Props {
		status: CarouselStatus;
		overdue?: boolean;
	}

	let { status, overdue = false }: Props = $props();

	const META: Record<CarouselStatus, { label: string; bg: string; fg: string; dot: string }> = {
		draft: {
			label: 'Draft',
			bg: 'bg-stone-100 dark:bg-slate-800',
			fg: 'text-stone-700 dark:text-slate-300',
			dot: 'bg-stone-400 dark:bg-slate-400'
		},
		in_review: {
			label: 'In Review',
			bg: 'bg-amber-50 dark:bg-amber-500/15',
			fg: 'text-amber-800 dark:text-amber-300',
			dot: 'bg-amber-500'
		},
		ready: {
			label: 'Ready',
			bg: 'bg-emerald-50 dark:bg-emerald-500/15',
			fg: 'text-emerald-800 dark:text-emerald-300',
			dot: 'bg-emerald-500'
		},
		publishing: {
			label: 'Publishing',
			bg: 'bg-sky-50 dark:bg-sky-500/15',
			fg: 'text-sky-800 dark:text-sky-300',
			dot: 'bg-sky-500'
		},
		published: {
			label: 'Published',
			bg: 'bg-teal-50 dark:bg-teal-500/15',
			fg: 'text-teal-800 dark:text-teal-300',
			dot: 'bg-teal-600 dark:bg-teal-400'
		},
		failed: {
			label: 'Failed',
			bg: 'bg-red-50 dark:bg-red-500/15',
			fg: 'text-red-700 dark:text-red-300',
			dot: 'bg-red-500'
		},
		archived: {
			label: 'Archived',
			bg: 'bg-neutral-100 dark:bg-slate-800/70',
			fg: 'text-neutral-600 dark:text-slate-400',
			dot: 'bg-neutral-400'
		}
	};

	const info = $derived(META[status] ?? META.draft);
</script>

<span class="inline-flex items-center gap-1.5 flex-wrap">
	<span class="inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-[11px] font-bold tracking-wide uppercase {info.bg} {info.fg}">
		<span class="h-1.5 w-1.5 rounded-full {info.dot}"></span>
		{info.label}
	</span>
	{#if overdue}
		<span class="inline-flex items-center rounded-full px-2 py-0.5 text-[10px] font-bold uppercase tracking-wide bg-amber-500 text-gray-900">
			Due Now
		</span>
	{/if}
</span>
