<script lang="ts">
	import { onMount } from 'svelte';
	import { api } from '#lib/api.ts';
	import { formatRelativeTime, GATE_TYPE_META } from '#lib/format.ts';
	import { inbox } from '#lib/stores/inbox.svelte.ts';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import type { PermissionRequest } from '#lib/types.ts';
	import {
		CheckCircle2,
		ExternalLink,
		Inbox,
		XCircle,
		RefreshCw,
		ShieldCheck
	} from 'lucide-svelte';

	let items = $state<PermissionRequest[]>([]);
	let loading = $state(true);
	let statusFilter = $state<'pending' | 'approved' | 'rejected' | 'all'>('pending');
	let gateFilter = $state<string>('all');
	let decisionNotes = $state<Record<string, string>>({});
	let busyId = $state<string | null>(null);

	function entityHref(item: PermissionRequest): string {
		if (item.entity_type === 'order') return `/orders/${item.entity_id}`;
		if (item.entity_type === 'carousel') return `/carousels/${item.entity_id}`;
		return '/research';
	}

	async function loadItems() {
		loading = true;
		try {
			const res = await api.listPermissions({
				status: statusFilter,
				gate_type: gateFilter !== 'all' ? gateFilter : undefined
			});
			items = res.items;
			inbox.setPendingCount(res.pending_count);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memuat Inbox Permission');
		} finally {
			loading = false;
		}
	}

	async function decide(item: PermissionRequest, decision: 'approve' | 'reject') {
		busyId = item.id;
		try {
			await api.decidePermission(item.id, decision, decisionNotes[item.id]);
			toast.success(
				decision === 'approve'
					? `"${item.title}" disetujui!`
					: `"${item.title}" ditolak / dikembalikan untuk revisi.`
			);
			await loadItems();
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memproses keputusan');
		} finally {
			busyId = null;
		}
	}

	onMount(() => {
		loadItems();
	});
</script>

<svelte:head>
	<title>Inbox Permission — diformat.id Dashboard</title>
</svelte:head>

<div class="space-y-6">
	<div class="flex flex-col sm:flex-row sm:items-end justify-between gap-4">
		<div class="space-y-2">
			<span class="pill-label pill-cobalt">
				<ShieldCheck class="h-3.5 w-3.5" />
				Human-in-the-Loop · Unified Approvals
			</span>
			<h1 class="text-3xl sm:text-4xl font-extrabold tracking-[-0.03em] leading-[1.1]" style="color: var(--ink-primary);">
				Inbox <span class="stabilo-mark">Permission.</span>
			</h1>
			<p class="text-sm max-w-2xl" style="color: var(--ink-muted);">
				Satu kotak masuk untuk menyetujui Quote &amp; Panduan, Outline sebelum build <code>.docx</code>, hasil QA, Studi Kasus Riset, dan Carousel IG.
			</p>
		</div>
		<button type="button" onclick={() => loadItems()} class="btn-ghost shrink-0">
			<RefreshCw class="h-4 w-4" />
			Refresh
		</button>
	</div>

	<!-- Status Filter Pills & Gate Tabs -->
	<div class="paper-card p-4 flex flex-col md:flex-row md:items-center justify-between gap-3">
		<div class="flex items-center gap-1.5 overflow-x-auto no-scrollbar">
			{#each [
				{ id: 'pending', label: `Pending (${inbox.pendingCount})` },
				{ id: 'approved', label: 'Approved' },
				{ id: 'rejected', label: 'Rejected' },
				{ id: 'all', label: 'Semua' }
			] as st (st.id)}
				<button
					type="button"
					onclick={() => {
						statusFilter = st.id as typeof statusFilter;
						loadItems();
					}}
					class="segmented-pill {statusFilter === st.id ? 'segmented-pill-active' : ''}"
				>
					{st.label}
				</button>
			{/each}
		</div>

		<select class="archival-input md:w-56" bind:value={gateFilter} onchange={() => loadItems()}>
			<option value="all">Semua Jenis Gerbang</option>
			<option value="order_quote">Order Quote &amp; Panduan</option>
			<option value="order_outline">Outline Gate</option>
			<option value="order_qa">QA Review Gate</option>
			<option value="research_idea">Research &amp; Flywheel</option>
			<option value="carousel_publish">Carousel IG Review</option>
		</select>
	</div>

	{#if loading}
		<div class="paper-card p-8 text-center text-sm" style="color: var(--ink-muted);">
			Memuat antrean approval...
		</div>
	{:else if items.length === 0}
		<div class="paper-card p-10 text-center space-y-2">
			<Inbox class="h-8 w-8 mx-auto" style="color: var(--ink-muted);" />
			<h2 class="font-extrabold text-base" style="color: var(--ink-primary);">Inbox bersih!</h2>
			<p class="text-sm" style="color: var(--ink-muted);">
				Tidak ada permintaan approval di filter <strong>{statusFilter}</strong>.
			</p>
		</div>
	{:else}
		<div class="space-y-4">
			{#each items as item (item.id)}
				<article class="paper-card p-5 sm:p-6 space-y-4">
					<div class="flex flex-col sm:flex-row sm:items-start justify-between gap-3">
						<div class="space-y-1.5">
							<div class="flex flex-wrap items-center gap-2">
								<span class="rounded-full bg-[#FEF08A] text-[#0F172A] px-2.5 py-0.5 text-[10px] font-extrabold uppercase tracking-[0.08em]">
									{GATE_TYPE_META[item.gate_type]?.badge ?? item.gate_type}
								</span>
								<span class="pill-label text-[10px]" style="background-color: var(--bg-subtle); color: var(--ink-secondary);">
									{item.status}
								</span>
								<span class="text-xs" style="color: var(--ink-muted);">
									{item.created_by} · {formatRelativeTime(item.created_at)}
								</span>
							</div>
							<h2 class="text-base sm:text-lg font-extrabold" style="color: var(--ink-primary);">
								{item.title}
							</h2>
							<p class="text-xs sm:text-sm" style="color: var(--ink-secondary);">
								{item.summary}
							</p>
						</div>

						<a href={entityHref(item)} class="btn-ghost text-xs py-1.5 px-3 shrink-0">
							Buka Item
							<ExternalLink class="h-3.5 w-3.5" />
						</a>
					</div>

					<!-- Payload Preview -->
					<pre class="rounded-xl border border-[#334155] bg-[#0F172A] text-slate-200 p-3.5 text-[11px] font-mono overflow-x-auto max-h-56">{JSON.stringify(item.payload, null, 2)}</pre>

					{#if item.status === 'pending'}
						<div class="flex flex-col sm:flex-row gap-2.5 pt-1">
							<input
								type="text"
								class="archival-input flex-1 text-xs"
								placeholder="Catatan Eksekutif (opsional, mis. margin sudah OK / perlu revisi bab 2)..."
								bind:value={decisionNotes[item.id]}
							/>
							<div class="flex items-center gap-2 shrink-0">
								<button
									type="button"
									disabled={busyId === item.id}
									onclick={() => decide(item, 'reject')}
									class="btn-danger text-xs py-2 px-3.5"
								>
									<XCircle class="h-4 w-4" />
									Reject / Revisi
								</button>
								<button
									type="button"
									disabled={busyId === item.id}
									onclick={() => decide(item, 'approve')}
									class="btn-cobalt text-xs py-2 px-4"
								>
									<CheckCircle2 class="h-4 w-4" />
									{busyId === item.id ? 'Memproses...' : 'Approve'}
								</button>
							</div>
						</div>
					{:else if item.decision_note || item.decided_by}
						<div class="rounded-xl border px-3.5 py-2.5 text-xs" style="border-color: var(--border-hairline); background-color: var(--bg-elevated); color: var(--ink-secondary);">
							Diputuskan oleh <strong style="color: var(--ink-primary);">{item.decided_by ?? 'admin'}</strong>
							{#if item.decided_at} · {formatRelativeTime(item.decided_at)}{/if}
							{#if item.decision_note} — “{item.decision_note}”{/if}
						</div>
					{/if}
				</article>
			{/each}
		</div>
	{/if}
</div>
