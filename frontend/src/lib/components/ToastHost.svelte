<script lang="ts">
	import { toast } from '#lib/stores/toast.svelte.ts';
	import { CheckCircle2, AlertCircle, Info, X } from 'lucide-svelte';
</script>

{#if toast.items.length > 0}
	<div class="fixed bottom-5 right-5 z-50 flex flex-col gap-2 max-w-sm w-full pointer-events-none px-4 sm:px-0">
		{#each toast.items as item (item.id)}
			<div
				class="pointer-events-auto flex items-start gap-2.5 rounded-xl border px-3.5 py-2.5 text-sm font-medium shadow-lg backdrop-blur-sm"
				style="background-color: var(--bg-surface); border-color: var(--border-hairline); color: var(--ink-primary);"
				role="status"
			>
				{#if item.kind === 'success'}
					<CheckCircle2 class="h-4 w-4 shrink-0 mt-0.5 text-emerald-500" />
				{:else if item.kind === 'error'}
					<AlertCircle class="h-4 w-4 shrink-0 mt-0.5 text-red-500" />
				{:else}
					<Info class="h-4 w-4 shrink-0 mt-0.5 text-[#2563EB] dark:text-[#93C5FD]" />
				{/if}
				<span class="flex-1 leading-snug">{item.message}</span>
				<button
					type="button"
					onclick={() => toast.dismiss(item.id)}
					class="opacity-60 hover:opacity-100 cursor-pointer"
					aria-label="Tutup notifikasi"
				>
					<X class="h-4 w-4" />
				</button>
			</div>
		{/each}
	</div>
{/if}
