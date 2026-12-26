<script lang="ts">
	import type { Activity } from '#lib/types.ts';
	import { formatRelativeTime, formatShortDate } from '#lib/format.ts';
	import {
		Bot,
		User,
		Clock,
		CheckCircle2,
		AlertTriangle,
		Lock,
		Unlock,
		Layers,
		FileEdit,
		Plus
	} from 'lucide-svelte';

	interface Props {
		activities: Activity[];
	}

	let { activities }: Props = $props();

	function actionLabel(action: string, details: Record<string, unknown>): string {
		switch (action) {
			case 'created':
				return `membuat carousel (${details.slide_count ?? 0} slide, status: ${details.status ?? 'draft'})`;
			case 'updated':
				return 'memperbarui metadata carousel';
			case 'status_changed':
				return `mengubah status dari ${details.from ?? '?'} → ${details.to ?? '?'}`;
			case 'slides_added':
				return `menambahkan ${details.added_count ?? 0} slide baru`;
			case 'slides_reordered':
				return `mengatur ulang urutan ${details.count ?? 0} slide`;
			case 'slide_replaced':
				return `mengonversi/mengganti file slide (${details.previous_filename ?? 'lama'} → ${details.filename ?? 'baru'})`;
			case 'slide_deleted':
				return `menghapus slide (${details.filename ?? 'file'})`;
			case 'claimed':
				return details.method === 'instagram_unified_login'
					? 'memulai publish langsung via Instagram Unified Login'
					: 'mengambil lock publishing untuk dikirim ke IG';
			case 'released':
				return 'melepas lock publishing kembali ke ready';
			case 'unlocked':
				return `force-unlock dari ${details.from ?? '?'} kembali ke ready`;
			case 'published':
				return details.method === 'instagram_unified_login'
					? `berhasil dipublikasikan via Unified Login (ID: ${details.ig_post_id ?? '-'})`
					: `berhasil dipublikasikan ke Instagram (ID: ${details.ig_post_id ?? '-'})`;
			case 'failed':
				return `gagal publish: ${details.error ?? 'unknown error'}`;
			default:
				return action;
		}
	}
</script>

{#if activities.length === 0}
	<div class="rounded-xl border border-dashed px-4 py-6 text-center text-sm" style="border-color: var(--border-hairline); color: var(--ink-muted);">
		Belum ada aktivitas tercatat untuk carousel ini.
	</div>
{:else}
	<ol class="relative border-l ml-3 space-y-4 py-1" style="border-color: var(--border-hairline);">
		{#each activities as act (act.id)}
			<li class="ml-5 relative">
				<span
					class="absolute -left-[31px] top-0.5 flex h-5 w-5 items-center justify-center rounded-full border"
					style="background-color: var(--bg-surface); border-color: var(--border-strong); color: {act.action === 'failed' ? 'var(--danger)' : act.action === 'published' ? 'var(--success)' : 'var(--accent-text)'};"
				>
					{#if act.action === 'created'}
						<Plus class="h-2.5 w-2.5" />
					{:else if act.action === 'published'}
						<CheckCircle2 class="h-2.5 w-2.5" />
					{:else if act.action === 'failed'}
						<AlertTriangle class="h-2.5 w-2.5" />
					{:else if act.action === 'claimed'}
						<Lock class="h-2.5 w-2.5" />
					{:else if act.action === 'unlocked' || act.action === 'released'}
						<Unlock class="h-2.5 w-2.5" />
					{:else if act.action === 'slides_added' || act.action === 'slides_reordered' || act.action === 'slide_deleted'}
						<Layers class="h-2.5 w-2.5" />
					{:else}
						<FileEdit class="h-2.5 w-2.5" />
					{/if}
				</span>
				<div class="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs">
					<span
						class="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 font-mono text-[11px] font-medium"
						style="background-color: var(--bg-subtle); color: var(--ink-primary);"
					>
						{#if act.actor_type === 'api_key'}
							<Bot class="h-3 w-3 text-[#2563EB] dark:text-[#93C5FD]" />
						{:else}
							<User class="h-3 w-3 opacity-70" />
						{/if}
						{act.actor_label}
					</span>
					<span class="inline-flex items-center gap-1 tabular-nums" style="color: var(--ink-muted);" title={formatShortDate(act.created_at)}>
						<Clock class="h-3 w-3" />
						{formatRelativeTime(act.created_at)}
					</span>
				</div>
				<p class="mt-1 text-sm leading-snug" style="color: var(--ink-secondary);">
					{actionLabel(act.action, act.details)}
				</p>
				{#if act.action === 'published' && typeof act.details.ig_permalink === 'string' && act.details.ig_permalink}
					<a
						href={act.details.ig_permalink}
						target="_blank"
						rel="noopener noreferrer"
						class="mt-1 inline-block text-xs font-semibold underline decoration-[#2563EB]/50 underline-offset-2"
						style="color: var(--accent-text);"
					>
						Buka post di Instagram →
					</a>
				{/if}
			</li>
		{/each}
	</ol>
{/if}
