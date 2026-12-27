<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { api } from '#lib/api.ts';
	import {
		copyToClipboard,
		DIVISION_META,
		formatIdr,
		formatRelativeTime,
		formatReporterName,
		formatShortDate,
		GATE_TYPE_META,
		getDivisionForGate,
		ORDER_STATUS_META,
		permissionEntityHref,
		type DivisionId
	} from '#lib/format.ts';
	import DivisionIcon from '#lib/components/DivisionIcon.svelte';
	import { inbox } from '#lib/stores/inbox.svelte.ts';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import type {
		Carousel,
		InstagramConnection,
		InstagramStatusResponse,
		MarketingOverviewResponse,
		Order,
		OrderStatsResponse,
		PermissionRequest,
		ResearchIdea,
		StatsResponse
	} from '#lib/types.ts';
	import {
		Activity,
		AlertTriangle,
		ArrowUpRight,
		Building2,
		Camera,
		Check,
		CheckCircle2,
		Clock,
		Copy,
		ExternalLink,
		FileText,
		Layers,
		RefreshCw,
		ShieldAlert,
		Sparkles,
		TrendingUp,
		Users,
		XCircle
	} from 'lucide-svelte';

	type DivisionFilter = 'all' | DivisionId;

	let selectedDivision = $state<DivisionFilter>('all');
	let loading = $state(true);
	let refreshing = $state(false);
	let autoRefresh = $state(true);
	let lastUpdatedAt = $state<string | null>(null);
	let loadWarningCount = $state(0);

	// Data snapshots per division
	let orderStats = $state<OrderStatsResponse | null>(null);
	let recentOrders = $state<Order[]>([]);
	let carouselStats = $state<StatsResponse | null>(null);
	let recentCarousels = $state<Carousel[]>([]);
	let igStatus = $state<InstagramStatusResponse | null>(null);
	let researchIdeas = $state<ResearchIdea[]>([]);
	let marketingOverview = $state<MarketingOverviewResponse | null>(null);

	// Interactive state
	let busyIdeaId = $state<string | null>(null);
	let generatingReport = $state(false);
	let copiedNote = $state(false);
	let busyPermId = $state<string | null>(null);
	let decisionNotes = $state<Record<string, string>>({});

	let refreshTimer: ReturnType<typeof setInterval> | null = null;
	let copiedTimer: ReturnType<typeof setTimeout> | null = null;

	const divisionOrder: DivisionId[] = ['workers', 'designer', 'researcher', 'marketing'];

	const activeOrdersCount = $derived.by(() => {
		if (!orderStats) return 0;
		const s = orderStats.by_status;
		return (
			s.intake_pending +
			s.quoted +
			s.outline_approval +
			s.drafting +
			s.qa_review +
			s.ready_to_send
		);
	});

	const designerQueueCount = $derived.by(() => {
		if (!carouselStats) return 0;
		return carouselStats.by_status.in_review + carouselStats.by_status.ready;
	});

	const activeIgConnection = $derived.by((): InstagramConnection | null => {
		if (!igStatus?.active_connection_id) return null;
		return igStatus.connections.find((c) => c.id === igStatus?.active_connection_id) ?? null;
	});

	const researchCounts = $derived.by(() => {
		const counts = { pending: 0, approved: 0, promoted: 0, rejected: 0 };
		for (const idea of researchIdeas) {
			if (idea.status in counts) {
				counts[idea.status] += 1;
			}
		}
		return counts;
	});

	const visiblePendingItems = $derived.by((): PermissionRequest[] => {
		if (selectedDivision === 'all') return inbox.pendingItems;
		return inbox.pendingItems.filter((item) => getDivisionForGate(item.gate_type) === selectedDivision);
	});

	const pendingCountByDivision = $derived.by((): Record<DivisionId, number> => {
		const counts: Record<DivisionId, number> = {
			workers: 0,
			designer: 0,
			researcher: 0,
			marketing: 0
		};
		for (const item of inbox.pendingItems) {
			counts[getDivisionForGate(item.gate_type)] += 1;
		}
		return counts;
	});

	const marketingReachDisplay = $derived.by(() => {
		const reach = marketingOverview?.live_metrics?.reach;
		if (reach === null || reach === undefined) return '—';
		return new Intl.NumberFormat('id-ID').format(reach);
	});

	const marketingNoteText = $derived.by(() => {
		return marketingOverview?.latest_report?.short_note?.trim() ?? '';
	});

	const igQuotaPercent = $derived.by(() => {
		const q = igStatus?.quota;
		if (!q || !q.quota_total || q.quota_total <= 0) return 0;
		return Math.min(100, Math.round((q.quota_usage / q.quota_total) * 100));
	});

	function showDivision(id: DivisionId): boolean {
		return selectedDivision === 'all' || selectedDivision === id;
	}

	function carouselStatusLabel(status: string): string {
		if (status === 'in_review') return 'Review';
		if (status === 'ready') return 'Siap Publish';
		if (status === 'publishing') return 'Publishing';
		if (status === 'published') return 'Published';
		if (status === 'failed') return 'Gagal';
		if (status === 'archived') return 'Arsip';
		return 'Draft';
	}

	function carouselStatusStyle(status: string): string {
		if (status === 'ready' || status === 'published') {
			return 'background-color: rgba(16, 185, 129, 0.14); color: #059669;';
		}
		if (status === 'failed') {
			return 'background-color: var(--danger-soft); color: var(--danger);';
		}
		if (status === 'in_review' || status === 'publishing') {
			return 'background-color: rgba(245, 158, 11, 0.16); color: #B45309;';
		}
		return 'background-color: var(--bg-subtle); color: var(--ink-secondary);';
	}

	function ideaStatusStyle(status: string): string {
		if (status === 'promoted') return 'background-color: var(--accent-soft); color: var(--accent-text);';
		if (status === 'approved') return 'background-color: rgba(16, 185, 129, 0.14); color: #059669;';
		if (status === 'rejected') return 'background-color: var(--danger-soft); color: var(--danger);';
		return 'background-color: #FEF08A; color: #0F172A;';
	}

	function orderUrgencyCount(stats: OrderStatsResponse | null): { key: string; label: string; count: number }[] {
		if (!stats) return [];
		const s = stats.by_status;
		return [
			{ key: 'intake_pending', label: 'Intake', count: s.intake_pending },
			{ key: 'quoted', label: 'Quoted', count: s.quoted },
			{ key: 'outline_approval', label: 'Outline', count: s.outline_approval },
			{ key: 'drafting', label: 'Drafting', count: s.drafting },
			{ key: 'qa_review', label: 'QA', count: s.qa_review },
			{ key: 'ready_to_send', label: 'Ready', count: s.ready_to_send }
		];
	}

	async function loadAll(silent = false) {
		if (!silent) refreshing = true;
		try {
			const results = await Promise.allSettled([
				api.ordersStats(),
				api.listOrders({ limit: 6, sort: 'deadline_asc' }),
				api.stats(),
				api.listCarousels({ limit: 6, sort: 'updated_desc' }),
				api.getInstagramStatus(true),
				api.listResearchIdeas(),
				api.getMarketingOverview(),
				inbox.refresh()
			]);

			let warnings = 0;

			if (results[0].status === 'fulfilled') orderStats = results[0].value;
			else warnings += 1;

			if (results[1].status === 'fulfilled') recentOrders = results[1].value.items;
			else warnings += 1;

			if (results[2].status === 'fulfilled') carouselStats = results[2].value;
			else warnings += 1;

			if (results[3].status === 'fulfilled') recentCarousels = results[3].value.items;
			else warnings += 1;

			if (results[4].status === 'fulfilled') igStatus = results[4].value;
			else warnings += 1;

			if (results[5].status === 'fulfilled') researchIdeas = results[5].value.items;
			else warnings += 1;

			if (results[6].status === 'fulfilled') marketingOverview = results[6].value;
			else warnings += 1;

			loadWarningCount = warnings;
			lastUpdatedAt = new Date().toISOString();
		} finally {
			loading = false;
			refreshing = false;
		}
	}

	function syncAutoRefresh() {
		if (refreshTimer) {
			clearInterval(refreshTimer);
			refreshTimer = null;
		}
		if (autoRefresh) {
			refreshTimer = setInterval(() => {
				loadAll(true);
			}, 30000);
		}
	}

	function toggleAutoRefresh() {
		autoRefresh = !autoRefresh;
		syncAutoRefresh();
		toast.success(autoRefresh ? 'Auto-refresh 30 detik aktif' : 'Auto-refresh dijeda');
	}

	async function handlePromoteIdea(idea: ResearchIdea) {
		busyIdeaId = idea.id;
		try {
			const created = await api.promoteResearchIdea(idea.id);
			toast.success(`Ide dipromote jadi draft carousel "${created.title}"`);
			await loadAll(true);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal promote ide ke Designer');
		} finally {
			busyIdeaId = null;
		}
	}

	async function handleGenerateWeeklyReport() {
		generatingReport = true;
		try {
			const report = await api.generateMarketingReport({ notify_inbox: true });
			toast.success(`Laporan "${report.week_label}" berhasil dibuat & dikirim ke meja ACC!`);
			await loadAll(true);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal membuat laporan mingguan');
		} finally {
			generatingReport = false;
		}
	}

	async function handleCopyMarketingNote() {
		if (!marketingNoteText) return;
		if (await copyToClipboard(marketingNoteText)) {
			copiedNote = true;
			toast.success('Note Singkat Marketing disalin!');
			if (copiedTimer) clearTimeout(copiedTimer);
			copiedTimer = setTimeout(() => {
				copiedNote = false;
			}, 2000);
		}
	}

	async function handleDecide(item: PermissionRequest, decision: 'approve' | 'reject') {
		busyPermId = item.id;
		try {
			await inbox.decideAndRefresh(item.id, decision, decisionNotes[item.id]);
			toast.success(
				decision === 'approve'
					? `"${item.title}" disetujui!`
					: `"${item.title}" diminta revisi.`
			);
			await loadAll(true);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memproses keputusan');
		} finally {
			busyPermId = null;
		}
	}

	onMount(() => {
		loadAll(false);
		syncAutoRefresh();
	});

	onDestroy(() => {
		if (refreshTimer) clearInterval(refreshTimer);
		if (copiedTimer) clearTimeout(copiedTimer);
	});
</script>

<svelte:head>
	<title>Kantor — Monitoring Divisi — diformat.id</title>
</svelte:head>

<div class="space-y-6">
	<!-- Header -->
	<div class="flex flex-col lg:flex-row lg:items-end justify-between gap-4">
		<div class="space-y-2">
			<span class="pill-label pill-cobalt">
				<Building2 class="h-3.5 w-3.5" />
				Workplace · Ruang Kendali Eksekutif
			</span>
			<h1 class="text-3xl sm:text-4xl font-extrabold tracking-[-0.03em] leading-[1.1]" style="color: var(--ink-primary);">
				Kantor &amp; pantauan <span class="stabilo-mark">4 divisi.</span>
			</h1>
			<p class="text-sm max-w-2xl" style="color: var(--ink-muted);">
				Satu layar untuk memantau progres Workers, Designer, Researcher, dan Marketing sekaligus memproses antrean ACC tanpa pindah-pindah tab.
			</p>
		</div>

		<div class="flex flex-wrap items-center gap-2 shrink-0">
			{#if lastUpdatedAt}
				<span class="text-[11px] font-medium inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg border" style="border-color: var(--border-hairline); color: var(--ink-muted); background-color: var(--bg-elevated);">
					<Clock class="h-3 w-3" />
					Update {formatRelativeTime(lastUpdatedAt)}
				</span>
			{/if}
			<button
				type="button"
				onclick={toggleAutoRefresh}
				class="btn-ghost text-xs py-2 px-3"
				style={autoRefresh ? 'border-color: var(--accent-soft-border); background-color: var(--accent-soft); color: var(--accent-text);' : ''}
			>
				<Activity class="h-3.5 w-3.5" />
				Auto 30s: {autoRefresh ? 'ON' : 'OFF'}
			</button>
			<button
				type="button"
				onclick={() => loadAll(false)}
				disabled={refreshing}
				class="btn-cobalt text-xs py-2 px-3.5"
			>
				<RefreshCw class="h-3.5 w-3.5 {refreshing ? 'animate-spin' : ''}" />
				Refresh Semua
			</button>
		</div>
	</div>

	{#if loadWarningCount > 0 && !loading}
		<div class="rounded-xl border px-4 py-2.5 flex items-center gap-2.5 text-xs font-medium" style="border-color: rgba(245, 158, 11, 0.35); background-color: rgba(245, 158, 11, 0.10); color: #B45309;">
			<AlertTriangle class="h-4 w-4 shrink-0" />
			<span>{loadWarningCount} sumber metrik sedang tidak merespons penuh. Data divisi lainnya tetap ditampilkan secara normal.</span>
		</div>
	{/if}

	<!-- Executive Pulse Bar (4 KPI Cards) -->
	<div class="grid grid-cols-2 lg:grid-cols-4 gap-3.5">
		<div class="paper-card p-4 space-y-2">
			<div class="flex items-center justify-between gap-2">
				<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Menunggu ACC</span>
				<span class="h-7 w-7 rounded-lg inline-flex items-center justify-center bg-[#FEF08A] text-[#0F172A]">
					<ShieldAlert class="h-4 w-4" />
				</span>
			</div>
			<p class="text-2xl sm:text-3xl font-extrabold tabular-nums" style="color: var(--ink-primary);">
				{inbox.pendingCount}
			</p>
			<p class="text-[11px]" style="color: var(--ink-muted);">
				Laporan lintas divisi siap diputuskan
			</p>
		</div>

		<div class="paper-card p-4 space-y-2">
			<div class="flex items-center justify-between gap-2">
				<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Order Aktif</span>
				<DivisionIcon division="workers" size="sm" badge />
			</div>
			<p class="text-2xl sm:text-3xl font-extrabold tabular-nums" style="color: var(--ink-primary);">
				{orderStats ? activeOrdersCount : '—'}
			</p>
			<p class="text-[11px]" style="color: var(--ink-muted);">
				{orderStats ? `${orderStats.due_soon_count} deadline dekat` : 'Memuat metrik Workers'}
			</p>
		</div>

		<div class="paper-card p-4 space-y-2">
			<div class="flex items-center justify-between gap-2">
				<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Review / Ready</span>
				<DivisionIcon division="designer" size="sm" badge />
			</div>
			<p class="text-2xl sm:text-3xl font-extrabold tabular-nums" style="color: var(--ink-primary);">
				{carouselStats ? designerQueueCount : '—'}
			</p>
			<p class="text-[11px]" style="color: var(--ink-muted);">
				{carouselStats ? `${carouselStats.ready_due_count} jatuh tempo publish` : 'Memuat metrik Designer'}
			</p>
		</div>

		<div class="paper-card p-4 space-y-2">
			<div class="flex items-center justify-between gap-2">
				<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Reach Minggu Ini</span>
				<DivisionIcon division="marketing" size="sm" badge />
			</div>
			<p class="text-2xl sm:text-3xl font-extrabold tabular-nums" style="color: var(--ink-primary);">
				{marketingReachDisplay}
			</p>
			<p class="text-[11px]" style="color: var(--ink-muted);">
				{marketingOverview ? `${marketingOverview.total_reports} laporan · ${marketingOverview.unacknowledged_count} belum dibaca` : 'Memuat metrik Marketing'}
			</p>
		</div>
	</div>

	<!-- Interactive Division Filter Tabs -->
	<div class="paper-card p-3 flex flex-wrap items-center gap-1.5">
		<button
			type="button"
			onclick={() => (selectedDivision = 'all')}
			class="segmented-pill inline-flex items-center gap-1.5 {selectedDivision === 'all' ? 'segmented-pill-active' : ''}"
		>
			<Users class="h-3.5 w-3.5" />
			Semua Divisi
			{#if inbox.pendingCount > 0}
				<span class="rounded-full bg-[#FEF08A] text-[#0F172A] px-1.5 py-0.5 text-[9.5px] font-extrabold tabular-nums">
					{inbox.pendingCount}
				</span>
			{/if}
		</button>

		{#each divisionOrder as divId (divId)}
			<button
				type="button"
				onclick={() => (selectedDivision = divId)}
				class="segmented-pill inline-flex items-center gap-1.5 {selectedDivision === divId ? 'segmented-pill-active' : ''}"
			>
				<DivisionIcon division={divId} size="xs" />
				{DIVISION_META[divId].name}
				{#if pendingCountByDivision[divId] > 0}
					<span class="rounded-full bg-[#FEF08A] text-[#0F172A] px-1.5 py-0.5 text-[9.5px] font-extrabold tabular-nums">
						{pendingCountByDivision[divId]}
					</span>
				{/if}
			</button>
		{/each}
	</div>

	<!-- 2x2 Office Grid (expands cleanly when 1 division is focused) -->
	{#if loading}
		<div class="paper-card p-10 text-center text-sm" style="color: var(--ink-muted);">
			Membuka ruang kantor &amp; memuat laporan 4 divisi...
		</div>
	{:else}
		<div class="grid grid-cols-1 {selectedDivision === 'all' ? 'xl:grid-cols-2' : ''} gap-5">
			<!-- DIVISI WORKERS -->
			{#if showDivision('workers')}
				<section class="paper-card p-5 space-y-4 flex flex-col">
					<div class="flex items-start justify-between gap-3">
						<div class="flex items-start gap-3 min-w-0">
							<DivisionIcon division="workers" size="lg" badge />
							<div class="min-w-0">
								<div class="flex flex-wrap items-center gap-2">
									<h2 class="text-base sm:text-lg font-extrabold" style="color: var(--ink-primary);">
										{DIVISION_META.workers.label}
									</h2>
									{#if pendingCountByDivision.workers > 0}
										<span class="rounded-full bg-[#FEF08A] text-[#0F172A] px-2 py-0.5 text-[10px] font-extrabold tabular-nums">
											{pendingCountByDivision.workers} menunggu ACC
										</span>
									{/if}
								</div>
								<p class="text-xs mt-0.5" style="color: var(--ink-muted);">
									{DIVISION_META.workers.roleDesc}
								</p>
							</div>
						</div>
						<a href="/orders" class="btn-ghost text-xs py-1.5 px-2.5 shrink-0">
							Buka
							<ArrowUpRight class="h-3.5 w-3.5" />
						</a>
					</div>

					<!-- Pipeline Status Chips -->
					<div class="grid grid-cols-3 sm:grid-cols-6 gap-2">
						{#each orderUrgencyCount(orderStats) as st (st.key)}
							<div class="rounded-xl border px-2.5 py-2 text-center" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="text-[10px] font-bold uppercase tracking-[0.04em] truncate" style="color: var(--ink-muted);">
									{st.label}
								</p>
								<p class="text-base font-extrabold tabular-nums mt-0.5" style="color: var(--ink-primary);">
									{st.count}
								</p>
							</div>
						{/each}
					</div>

					{#if orderStats}
						<div class="flex flex-wrap items-center justify-between gap-2 text-xs rounded-xl border px-3 py-2" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
							<span style="color: var(--ink-muted);">Omzet Order Selesai (ACC)</span>
							<span class="font-extrabold tabular-nums" style="color: var(--ink-primary);">
								{formatIdr(orderStats.completed_revenue_idr)}
							</span>
						</div>
					{/if}

					<!-- Nearest Deadlines -->
					<div class="space-y-2 flex-1">
						<p class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
							Deadline Terdekat
						</p>
						{#if recentOrders.length === 0}
							<div class="rounded-xl border p-4 text-xs text-center" style="border-color: var(--border-hairline); color: var(--ink-muted);">
								Belum ada order masuk.
							</div>
						{:else}
							<div class="space-y-1.5">
								{#each recentOrders as order (order.id)}
									<a
										href="/orders/{order.id}"
										class="flex items-center justify-between gap-3 rounded-xl border px-3 py-2.5 transition-colors hover:border-[#2563EB]"
										style="border-color: var(--border-hairline); background-color: var(--bg-elevated);"
									>
										<div class="min-w-0">
											<div class="flex items-center gap-2">
												<span class="font-mono text-xs font-extrabold" style="color: var(--ink-primary);">
													{order.order_code}
												</span>
												<span class="text-xs font-semibold truncate" style="color: var(--ink-secondary);">
													{order.client_name}
												</span>
											</div>
											<p class="text-[11px] mt-0.5 truncate" style="color: var(--ink-muted);">
												{order.report_type.toUpperCase()} · Deadline {formatShortDate(order.deadline_at)}
											</p>
										</div>
										<span class="pill-label text-[10px] shrink-0" style="background-color: var(--accent-soft); color: var(--accent-text);">
											{ORDER_STATUS_META[order.status]?.shortLabel ?? order.status}
										</span>
									</a>
								{/each}
							</div>
						{/if}
					</div>
				</section>
			{/if}

			<!-- DIVISI DESIGNER -->
			{#if showDivision('designer')}
				<section class="paper-card p-5 space-y-4 flex flex-col">
					<div class="flex items-start justify-between gap-3">
						<div class="flex items-start gap-3 min-w-0">
							<DivisionIcon division="designer" size="lg" badge />
							<div class="min-w-0">
								<div class="flex flex-wrap items-center gap-2">
									<h2 class="text-base sm:text-lg font-extrabold" style="color: var(--ink-primary);">
										{DIVISION_META.designer.label}
									</h2>
									{#if pendingCountByDivision.designer > 0}
										<span class="rounded-full bg-[#FEF08A] text-[#0F172A] px-2 py-0.5 text-[10px] font-extrabold tabular-nums">
											{pendingCountByDivision.designer} menunggu ACC
										</span>
									{/if}
								</div>
								<p class="text-xs mt-0.5" style="color: var(--ink-muted);">
									{DIVISION_META.designer.roleDesc}
								</p>
							</div>
						</div>
						<div class="flex items-center gap-1.5 shrink-0">
							<a href="/integrations/instagram" class="btn-ghost text-xs py-1.5 px-2.5" title="Integrasi Instagram">
								<Camera class="h-3.5 w-3.5" />
							</a>
							<a href="/" class="btn-ghost text-xs py-1.5 px-2.5">
								Buka
								<ArrowUpRight class="h-3.5 w-3.5" />
							</a>
						</div>
					</div>

					<!-- Queue Stats -->
					{#if carouselStats}
						<div class="grid grid-cols-2 sm:grid-cols-4 gap-2">
							<div class="rounded-xl border px-3 py-2 text-center" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="text-[10px] font-bold uppercase tracking-[0.04em]" style="color: var(--ink-muted);">Draft</p>
								<p class="text-base font-extrabold tabular-nums mt-0.5" style="color: var(--ink-primary);">{carouselStats.by_status.draft}</p>
							</div>
							<div class="rounded-xl border px-3 py-2 text-center" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="text-[10px] font-bold uppercase tracking-[0.04em]" style="color: var(--ink-muted);">Review</p>
								<p class="text-base font-extrabold tabular-nums mt-0.5" style="color: var(--ink-primary);">{carouselStats.by_status.in_review}</p>
							</div>
							<div class="rounded-xl border px-3 py-2 text-center" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="text-[10px] font-bold uppercase tracking-[0.04em]" style="color: var(--ink-muted);">Siap</p>
								<p class="text-base font-extrabold tabular-nums mt-0.5" style="color: var(--ink-primary);">{carouselStats.by_status.ready}</p>
							</div>
							<div class="rounded-xl border px-3 py-2 text-center" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="text-[10px] font-bold uppercase tracking-[0.04em]" style="color: var(--ink-muted);">Published</p>
								<p class="text-base font-extrabold tabular-nums mt-0.5" style="color: var(--ink-primary);">{carouselStats.by_status.published}</p>
							</div>
						</div>
					{/if}

					<!-- Instagram Unified Login Status & Quota Bar -->
					<div class="rounded-xl border p-3 space-y-2" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
						<div class="flex items-center justify-between gap-2 text-xs">
							<div class="flex items-center gap-2 min-w-0">
								<span
									class="h-2 w-2 rounded-full shrink-0"
									style="background-color: {activeIgConnection ? '#10B981' : '#94A3B8'};"
								></span>
								<span class="font-bold truncate" style="color: var(--ink-primary);">
									{#if activeIgConnection}
										@{activeIgConnection.username ?? activeIgConnection.ig_account_id} · Unified Login
									{:else}
										Instagram belum terhubung
									{/if}
								</span>
							</div>
							<a href="/integrations/instagram" class="text-[11px] font-bold hover:underline shrink-0" style="color: var(--accent-text);">
								Kelola IG
							</a>
						</div>
						{#if igStatus?.quota && igStatus.quota.quota_total}
							<div class="space-y-1">
								<div class="flex items-center justify-between text-[11px]" style="color: var(--ink-muted);">
									<span>Kuota Publish 24 Jam</span>
									<span class="font-bold tabular-nums">{igStatus.quota.quota_usage}/{igStatus.quota.quota_total}</span>
								</div>
								<div class="h-1.5 w-full rounded-full overflow-hidden" style="background-color: var(--bg-subtle);">
									<div
										class="h-full rounded-full transition-all"
										style="width: {igQuotaPercent}%; background-color: {igQuotaPercent > 85 ? '#DC2626' : '#7C3AED'};"
									></div>
								</div>
							</div>
						{/if}
					</div>

					<!-- Latest Carousels -->
					<div class="space-y-2 flex-1">
						<p class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
							Carousel Terbaru
						</p>
						{#if recentCarousels.length === 0}
							<div class="rounded-xl border p-4 text-xs text-center" style="border-color: var(--border-hairline); color: var(--ink-muted);">
								Belum ada carousel di Studio.
							</div>
						{:else}
							<div class="space-y-1.5">
								{#each recentCarousels as carousel (carousel.id)}
									<a
										href="/carousels/{carousel.id}"
										class="flex items-center justify-between gap-3 rounded-xl border px-3 py-2.5 transition-colors hover:border-[#7C3AED]"
										style="border-color: var(--border-hairline); background-color: var(--bg-elevated);"
									>
										<div class="flex items-center gap-2.5 min-w-0">
											{#if carousel.slides.length > 0}
												<img
													src={carousel.slides[0].url}
													alt={carousel.title}
													class="h-9 w-7 rounded-md object-cover shrink-0 border"
													style="border-color: var(--border-hairline);"
												/>
											{:else}
												<div class="h-9 w-7 rounded-md flex items-center justify-center shrink-0 border" style="border-color: var(--border-hairline); background-color: var(--bg-subtle); color: var(--ink-muted);">
													<Layers class="h-3.5 w-3.5" />
												</div>
											{/if}
											<div class="min-w-0">
												<p class="text-xs font-extrabold truncate" style="color: var(--ink-primary);">
													{carousel.title}
												</p>
												<p class="text-[11px] mt-0.5 truncate" style="color: var(--ink-muted);">
													{carousel.slides.length} slide · {formatRelativeTime(carousel.updated_at)}
												</p>
											</div>
										</div>
										<span class="rounded-full px-2 py-0.5 text-[10px] font-extrabold shrink-0" style={carouselStatusStyle(carousel.status)}>
											{carouselStatusLabel(carousel.status)}
										</span>
									</a>
								{/each}
							</div>
						{/if}
					</div>
				</section>
			{/if}

			<!-- DIVISI RESEARCHER -->
			{#if showDivision('researcher')}
				<section class="paper-card p-5 space-y-4 flex flex-col">
					<div class="flex items-start justify-between gap-3">
						<div class="flex items-start gap-3 min-w-0">
							<DivisionIcon division="researcher" size="lg" badge />
							<div class="min-w-0">
								<div class="flex flex-wrap items-center gap-2">
									<h2 class="text-base sm:text-lg font-extrabold" style="color: var(--ink-primary);">
										{DIVISION_META.researcher.label}
									</h2>
									{#if pendingCountByDivision.researcher > 0}
										<span class="rounded-full bg-[#FEF08A] text-[#0F172A] px-2 py-0.5 text-[10px] font-extrabold tabular-nums">
											{pendingCountByDivision.researcher} menunggu ACC
										</span>
									{/if}
								</div>
								<p class="text-xs mt-0.5" style="color: var(--ink-muted);">
									{DIVISION_META.researcher.roleDesc}
								</p>
							</div>
						</div>
						<a href="/research" class="btn-ghost text-xs py-1.5 px-2.5 shrink-0">
							Buka
							<ArrowUpRight class="h-3.5 w-3.5" />
						</a>
					</div>

					<!-- Status Summary -->
					<div class="grid grid-cols-3 gap-2">
						<div class="rounded-xl border px-3 py-2 text-center" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
							<p class="text-[10px] font-bold uppercase tracking-[0.04em]" style="color: var(--ink-muted);">Pending</p>
							<p class="text-base font-extrabold tabular-nums mt-0.5" style="color: var(--ink-primary);">{researchCounts.pending}</p>
						</div>
						<div class="rounded-xl border px-3 py-2 text-center" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
							<p class="text-[10px] font-bold uppercase tracking-[0.04em]" style="color: var(--ink-muted);">Approved</p>
							<p class="text-base font-extrabold tabular-nums mt-0.5" style="color: var(--ink-primary);">{researchCounts.approved}</p>
						</div>
						<div class="rounded-xl border px-3 py-2 text-center" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
							<p class="text-[10px] font-bold uppercase tracking-[0.04em]" style="color: var(--ink-muted);">Promoted</p>
							<p class="text-base font-extrabold tabular-nums mt-0.5" style="color: var(--ink-primary);">{researchCounts.promoted}</p>
						</div>
					</div>

					<!-- Latest Ideas with 1-click Promote -->
					<div class="space-y-2 flex-1">
						<p class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
							Ide Konten Terbaru
						</p>
						{#if researchIdeas.length === 0}
							<div class="rounded-xl border p-4 text-xs text-center" style="border-color: var(--border-hairline); color: var(--ink-muted);">
								Belum ada ide konten. Selesaikan order (ACC) untuk mengirim studi kasus anonim ke Researcher.
							</div>
						{:else}
							<div class="space-y-2">
								{#each researchIdeas.slice(0, 6) as idea (idea.id)}
									<div class="rounded-xl border p-3 space-y-2" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
										<div class="flex items-start justify-between gap-2">
											<div class="min-w-0">
												<div class="flex flex-wrap items-center gap-1.5 mb-0.5">
													<span class="rounded-full px-2 py-0.5 text-[9.5px] font-extrabold uppercase" style={ideaStatusStyle(idea.status)}>
														{idea.status}
													</span>
													<span class="text-[10px] font-bold uppercase" style="color: var(--ink-muted);">
														{idea.idea_type === 'before_after' ? 'Before/After' : 'Tutorial'}
													</span>
												</div>
												<p class="text-xs font-extrabold leading-snug" style="color: var(--ink-primary);">
													{idea.title}
												</p>
											</div>
											{#if idea.status === 'approved'}
												<button
													type="button"
													disabled={busyIdeaId === idea.id}
													onclick={() => handlePromoteIdea(idea)}
													class="btn-cobalt text-[11px] py-1 px-2.5 shrink-0"
												>
													<Sparkles class="h-3 w-3" />
													{busyIdeaId === idea.id ? 'Proses...' : 'Promote'}
												</button>
											{:else if idea.promoted_carousel_id}
												<a
													href="/carousels/{idea.promoted_carousel_id}"
													class="btn-ghost text-[11px] py-1 px-2.5 shrink-0"
												>
													Carousel
													<ExternalLink class="h-3 w-3" />
												</a>
											{/if}
										</div>
										{#if idea.hook}
											<p class="text-[11px] line-clamp-2" style="color: var(--ink-secondary);">
												{idea.hook}
											</p>
										{/if}
									</div>
								{/each}
							</div>
						{/if}
					</div>
				</section>
			{/if}

			<!-- DIVISI MARKETING -->
			{#if showDivision('marketing')}
				<section class="paper-card p-5 space-y-4 flex flex-col">
					<div class="flex items-start justify-between gap-3">
						<div class="flex items-start gap-3 min-w-0">
							<DivisionIcon division="marketing" size="lg" badge />
							<div class="min-w-0">
								<div class="flex flex-wrap items-center gap-2">
									<h2 class="text-base sm:text-lg font-extrabold" style="color: var(--ink-primary);">
										{DIVISION_META.marketing.label}
									</h2>
									{#if pendingCountByDivision.marketing > 0}
										<span class="rounded-full bg-[#FEF08A] text-[#0F172A] px-2 py-0.5 text-[10px] font-extrabold tabular-nums">
											{pendingCountByDivision.marketing} menunggu ACC
										</span>
									{/if}
								</div>
								<p class="text-xs mt-0.5" style="color: var(--ink-muted);">
									{DIVISION_META.marketing.roleDesc}
								</p>
							</div>
						</div>
						<a href="/marketing" class="btn-ghost text-xs py-1.5 px-2.5 shrink-0">
							Buka
							<ArrowUpRight class="h-3.5 w-3.5" />
						</a>
					</div>

					<!-- Weekly KPI Mini-Grid -->
					<div class="grid grid-cols-2 sm:grid-cols-4 gap-2">
						<div class="rounded-xl border px-3 py-2 text-center" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
							<p class="text-[10px] font-bold uppercase tracking-[0.04em]" style="color: var(--ink-muted);">Reach</p>
							<p class="text-base font-extrabold tabular-nums mt-0.5" style="color: var(--ink-primary);">{marketingReachDisplay}</p>
						</div>
						<div class="rounded-xl border px-3 py-2 text-center" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
							<p class="text-[10px] font-bold uppercase tracking-[0.04em]" style="color: var(--ink-muted);">ER%</p>
							<p class="text-base font-extrabold tabular-nums mt-0.5" style="color: var(--ink-primary);">
								{marketingOverview ? `${marketingOverview.live_metrics.engagement_rate_pct.toFixed(1)}%` : '—'}
							</p>
						</div>
						<div class="rounded-xl border px-3 py-2 text-center" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
							<p class="text-[10px] font-bold uppercase tracking-[0.04em]" style="color: var(--ink-muted);">Saves</p>
							<p class="text-base font-extrabold tabular-nums mt-0.5" style="color: var(--ink-primary);">
								{marketingOverview ? marketingOverview.live_metrics.saves : '—'}
							</p>
						</div>
						<div class="rounded-xl border px-3 py-2 text-center" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
							<p class="text-[10px] font-bold uppercase tracking-[0.04em]" style="color: var(--ink-muted);">DM Masuk</p>
							<p class="text-base font-extrabold tabular-nums mt-0.5" style="color: var(--ink-primary);">
								{marketingOverview ? marketingOverview.live_metrics.dm_inquiries : '—'}
							</p>
						</div>
					</div>

					<!-- Stabilo Note Singkat -->
					<div class="rounded-xl border p-4 space-y-2.5 flex-1" style="border-color: rgba(217, 119, 6, 0.30); background-color: rgba(254, 240, 138, 0.22);">
						<div class="flex items-center justify-between gap-2">
							<span class="text-[10.5px] font-extrabold uppercase tracking-[0.06em] inline-flex items-center gap-1.5" style="color: #B45309;">
								<TrendingUp class="h-3.5 w-3.5" />
								Note Singkat Mingguan
								{#if marketingOverview?.latest_report}
									· {marketingOverview.latest_report.week_label}
								{/if}
							</span>
							{#if marketingNoteText}
								<button
									type="button"
									onclick={handleCopyMarketingNote}
									class="btn-ghost text-[11px] py-1 px-2"
								>
									{#if copiedNote}
										<Check class="h-3 w-3 text-emerald-600" />
										Disalin
									{:else}
										<Copy class="h-3 w-3" />
										Salin Note
									{/if}
								</button>
							{/if}
						</div>

						{#if marketingNoteText}
							<p class="text-xs sm:text-sm leading-relaxed font-medium" style="color: var(--ink-primary);">
								{marketingNoteText}
							</p>
						{:else}
							<p class="text-xs leading-relaxed" style="color: var(--ink-muted);">
								Belum ada laporan mingguan Marketing. Klik tombol di bawah untuk membuat ringkasan performa &amp; Note Singkat otomatis.
							</p>
						{/if}
					</div>

					<div class="flex flex-wrap items-center justify-between gap-2 pt-1">
						<span class="text-[11px]" style="color: var(--ink-muted);">
							{#if marketingOverview}
								LLM: <strong style="color: var(--ink-secondary);">{marketingOverview.llm_configured ? marketingOverview.llm_model : 'Fallback Heuristik'}</strong>
							{/if}
						</span>
						<button
							type="button"
							disabled={generatingReport}
							onclick={handleGenerateWeeklyReport}
							class="btn-cobalt text-xs py-2 px-3.5"
						>
							<Sparkles class="h-3.5 w-3.5" />
							{generatingReport ? 'Menyusun Laporan...' : 'Generate Laporan Mingguan'}
						</button>
					</div>
				</section>
			{/if}
		</div>

		<!-- Interactive Meja Persetujuan Divisi -->
		<section class="paper-card p-5 sm:p-6 space-y-4">
			<div class="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
				<div class="space-y-0.5">
					<h2 class="text-base sm:text-lg font-extrabold flex items-center gap-2" style="color: var(--ink-primary);">
						<FileText class="h-4.5 w-4.5" style="color: var(--accent-text);" />
						Meja Persetujuan Divisi
						<span class="rounded-full bg-[#FEF08A] text-[#0F172A] px-2 py-0.5 text-[10.5px] font-extrabold tabular-nums">
							{visiblePendingItems.length}
						</span>
					</h2>
					<p class="text-xs" style="color: var(--ink-muted);">
						{#if selectedDivision === 'all'}
							Menampilkan semua laporan pending dari 4 divisi. Klik ACC atau Revisi langsung dari sini.
						{:else}
							Difilter khusus untuk {DIVISION_META[selectedDivision].label}.
						{/if}
					</p>
				</div>
				<a href="/inbox" class="btn-ghost text-xs py-1.5 px-3 shrink-0">
					Buka Pusat Persetujuan
					<ExternalLink class="h-3.5 w-3.5" />
				</a>
			</div>

			{#if visiblePendingItems.length === 0}
				<div class="rounded-xl border p-8 text-center space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
					<CheckCircle2 class="h-7 w-7 mx-auto text-emerald-500" />
					<p class="text-sm font-bold" style="color: var(--ink-primary);">
						Semua antrean di {selectedDivision === 'all' ? 'kantor' : DIVISION_META[selectedDivision].label} sudah bersih!
					</p>
					<p class="text-xs" style="color: var(--ink-muted);">
						Permintaan ACC baru dari tim akan otomatis muncul di meja ini.
					</p>
				</div>
			{:else}
				<div class="space-y-3">
					{#each visiblePendingItems as item (item.id)}
						<article class="rounded-xl border p-4 space-y-3" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
							<div class="flex flex-col sm:flex-row sm:items-start justify-between gap-3">
								<div class="flex items-start gap-3 min-w-0">
									<DivisionIcon division={getDivisionForGate(item.gate_type)} size="md" badge class="mt-0.5" />
									<div class="space-y-1 min-w-0">
										<div class="flex flex-wrap items-center gap-1.5">
											<span
												class="text-[11px] font-extrabold"
												style="color: {DIVISION_META[getDivisionForGate(item.gate_type)].badgeText};"
											>
												{DIVISION_META[getDivisionForGate(item.gate_type)].label}
											</span>
											<span class="rounded-full bg-[#FEF08A] text-[#0F172A] px-2 py-0.5 text-[9.5px] font-extrabold uppercase tracking-[0.06em]">
												{GATE_TYPE_META[item.gate_type]?.badge ?? item.gate_type}
											</span>
											<span class="text-[11px] font-semibold" style="color: var(--accent-text);">
												Dari: {formatReporterName(item.created_by, item.gate_type)}
											</span>
											<span class="text-[11px]" style="color: var(--ink-muted);">
												· {formatRelativeTime(item.created_at)}
											</span>
										</div>
										<h3 class="text-sm sm:text-base font-extrabold" style="color: var(--ink-primary);">
											{item.title}
										</h3>
										<p class="text-xs sm:text-sm" style="color: var(--ink-secondary);">
											{item.summary}
										</p>
									</div>
								</div>

								<a
									href={permissionEntityHref(item.entity_type, item.entity_id)}
									class="btn-ghost text-xs py-1.5 px-2.5 shrink-0"
								>
									Buka
									<ExternalLink class="h-3.5 w-3.5" />
								</a>
							</div>

							<div class="flex flex-col sm:flex-row sm:items-center gap-2 pt-2 border-t" style="border-color: var(--border-hairline);">
								<input
									type="text"
									class="archival-input text-xs py-1.5 flex-1"
									placeholder="Catatan Eksekutif (opsional untuk ACC / Revisi)"
									bind:value={decisionNotes[item.id]}
								/>
								<div class="flex items-center justify-end gap-1.5 shrink-0">
									<button
										type="button"
										disabled={busyPermId === item.id}
										onclick={() => handleDecide(item, 'reject')}
										class="btn-ghost text-xs py-1.5 px-3"
										style="color: var(--danger); border-color: var(--danger-border);"
									>
										<XCircle class="h-3.5 w-3.5" />
										Revisi
									</button>
									<button
										type="button"
										disabled={busyPermId === item.id}
										onclick={() => handleDecide(item, 'approve')}
										class="btn-cobalt text-xs py-1.5 px-3.5"
									>
										<CheckCircle2 class="h-3.5 w-3.5" />
										{busyPermId === item.id ? 'Proses...' : 'ACC'}
									</button>
								</div>
							</div>
						</article>
					{/each}
				</div>
			{/if}
		</section>
	{/if}
</div>
