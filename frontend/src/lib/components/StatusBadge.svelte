<script lang="ts">
	import type { CarouselStatus } from '#lib/types.ts';

	interface Props {
		status: CarouselStatus;
		overdue?: boolean;
	}

	let { status, overdue = false }: Props = $props();

	const META: Record<CarouselStatus, { label: string; classes: string; dot: string }> = {
		draft: {
			label: 'Draft',
			classes: 'bg-slate-100 text-slate-700 border border-slate-200 dark:bg-slate-800 dark:text-slate-300 dark:border-slate-700',
			dot: 'bg-slate-400'
		},
		in_review: {
			label: 'In Review',
			classes: 'bg-[#FEF08A] text-[#0F172A] border border-[#FDE047]',
			dot: 'bg-[#0F172A]'
		},
		ready: {
			label: 'Ready',
			classes: 'bg-[#EFF6FF] text-[#2563EB] border border-[#BFDBFE] dark:bg-blue-500/15 dark:text-[#93C5FD] dark:border-blue-400/30',
			dot: 'bg-[#2563EB] dark:bg-[#93C5FD]'
		},
		publishing: {
			label: 'Publishing',
			classes: 'bg-[#0F172A] text-[#93C5FD] border border-[#1E293B] dark:bg-slate-800 dark:text-[#93C5FD] dark:border-slate-600',
			dot: 'bg-[#93C5FD]'
		},
		published: {
			label: 'Published',
			classes: 'bg-emerald-50 text-emerald-700 border border-emerald-200 dark:bg-emerald-500/15 dark:text-emerald-300 dark:border-emerald-400/30',
			dot: 'bg-emerald-500'
		},
		failed: {
			label: 'Failed',
			classes: 'bg-[#FEF2F2] text-[#DC2626] border border-[#FECACA] dark:bg-red-500/15 dark:text-red-300 dark:border-red-400/30',
			dot: 'bg-[#DC2626] dark:bg-red-400'
		},
		archived: {
			label: 'Archived',
			classes: 'bg-slate-100/80 text-slate-500 border border-slate-200 dark:bg-slate-800/60 dark:text-slate-400 dark:border-slate-700',
			dot: 'bg-slate-400'
		}
	};

	const info = $derived(META[status] ?? META.draft);
</script>

<span class="inline-flex items-center gap-1.5 flex-wrap">
	<span class="inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-[10.5px] font-bold tracking-[0.08em] uppercase {info.classes}">
		<span class="h-1.5 w-1.5 rounded-full {info.dot}"></span>
		{info.label}
	</span>
	{#if overdue}
		<span class="inline-flex items-center rounded-full px-2 py-0.5 text-[10px] font-bold uppercase tracking-[0.06em] bg-[#2563EB] text-white">
			Due Now
		</span>
	{/if}
</span>
