<script lang="ts">
	import { page } from '$app/state';
	import { api } from '#lib/api.ts';
	import {
		copyToClipboard,
		formatIdr,
		formatRelativeTime,
		formatShortDate
	} from '#lib/format.ts';
	import { inbox } from '#lib/stores/inbox.svelte.ts';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import type {
		MarketingMetricsSnapshot,
		MarketingOverviewResponse,
		MarketingReportStatus,
		MarketingWeeklyReport
	} from '#lib/types.ts';
	import {
		AlertTriangle,
		BarChart3,
		Bot,
		Calendar,
		Camera,
		Check,
		CheckCircle2,
		Copy,
		ExternalLink,
		Eye,
		Heart,
		Megaphone,
		MessageCircle,
		Plus,
		RefreshCw,
		Sparkles,
		Target,
		Trash2,
		TrendingUp,
		Users,
		X
	} from 'lucide-svelte';

	let overview = $state<MarketingOverviewResponse | null>(null);
	let reports = $state<MarketingWeeklyReport[]>([]);
	let selectedId = $state<string | null>(null);
	let viewingLive = $state(false);
	let loading = $state(true);
	let channelFilter = $state<string>('all');
	let busyAction = $state(false);
	let copiedNote = $state(false);

	let execNoteDraft = $state('');
	let deleteTarget = $state<MarketingWeeklyReport | null>(null);

	// Generate modal state
	let showGenerateModal = $state(false);
	let generating = $state(false);
	let genStart = $state('');
	let genEnd = $state('');
	let genChannel = $state<'all' | 'instagram' | 'tiktok' | 'threads'>('all');
	let genFocus = $state('');
	let genNotifyInbox = $state(true);
	let showManualMetrics = $state(false);

	let manReach = $state<string | number | null>('');
	let manImpressions = $state<string | number | null>('');
	let manFollowersTotal = $state<string | number | null>('');
	let manFollowersDelta = $state<string | number | null>('');
	let manProfileVisits = $state<string | number | null>('');
	let manLikes = $state<string | number | null>('');
	let manComments = $state<string | number | null>('');
	let manSaves = $state<string | number | null>('');
	let manShares = $state<string | number | null>('');
	let manDmInquiries = $state<string | number | null>('');
	let manExtraNotes = $state('');

	const selectedReport = $derived(
		viewingLive ? null : (reports.find((r) => r.id === selectedId) ?? reports[0] ?? null)
	);

	const activeMetrics = $derived<MarketingMetricsSnapshot | null>(
		selectedReport ? selectedReport.metrics : (overview?.live_metrics ?? null)
	);

	const maxDailyBar = $derived.by(() => {
		const pts = activeMetrics?.daily_trend ?? [];
		let max = 1;
		for (const p of pts) {
			const val = Math.max(p.posts_published * 10 + p.orders_received * 12, p.interactions);
			if (val > max) max = val;
		}
		return max;
	});

	const maxCategoryCount = $derived.by(() => {
		const cats = activeMetrics?.category_breakdown ?? [];
		let max = 1;
		for (const c of cats) {
			if (c.count > max) max = c.count;
		}
		return max;
	});

	function formatDateInput(offsetDays: number): string {
		const d = new Date(Date.now() + offsetDays * 24 * 60 * 60 * 1000);
		const pad = (n: number) => String(n).padStart(2, '0');
		return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
	}

	function parseOptInt(raw: string | number | null | undefined): number | undefined {
		const t = String(raw ?? '').trim();
		if (!t) return undefined;
		const n = Number(t);
		return Number.isFinite(n) ? Math.round(n) : undefined;
	}

	function channelBadgeLabel(ch: string): string {
		switch (ch) {
			case 'instagram':
				return 'Instagram';
			case 'tiktok':
				return 'TikTok';
			case 'threads':
				return 'Threads';
			default:
				return 'Multi-Kanal';
		}
	}

	function reportStatusMeta(st: MarketingReportStatus): { label: string; style: string } {
		if (st === 'acknowledged') {
			return {
				label: 'Sudah ACC',
				style: 'background-color: var(--success-soft); color: var(--success);'
			};
		}
		if (st === 'revision_requested') {
			return {
				label: 'Perlu Revisi',
				style: 'background-color: var(--danger-soft); color: var(--danger);'
			};
		}
		return {
			label: 'Menunggu Review',
			style: 'background-color: #FEF08A; color: #0F172A;'
		};
	}

	function impactMeta(impact: string): { label: string; style: string } {
		if (impact === 'positive') {
			return {
				label: 'Positif',
				style: 'background-color: var(--success-soft); color: var(--success);'
			};
		}
		if (impact === 'warning') {
			return {
				label: 'Perlu Perhatian',
				style: 'background-color: #FEF08A; color: #0F172A;'
			};
		}
		return {
			label: 'Netral',
			style: 'background-color: var(--bg-subtle); color: var(--ink-secondary);'
		};
	}

	function sourceBadgeLabel(raw: string): string {
		const parts = raw.split('+').filter(Boolean);
		return parts
			.map((p) => {
				if (p === 'instagram_unified_login') return 'IG Live';
				if (p === 'manual_input') return 'Input Manual';
				return 'Telemetri Internal';
			})
			.join(' + ');
	}

	function dailyBarPercent(posts: number, orders: number, interactions: number): number {
		const value = Math.max(posts * 10 + orders * 12, interactions);
		if (value <= 0) return 6;
		return Math.max(10, Math.min(100, Math.round((value / maxDailyBar) * 100)));
	}

	function categoryPercent(count: number): number {
		if (count <= 0) return 0;
		return Math.max(8, Math.min(100, Math.round((count / maxCategoryCount) * 100)));
	}

	function syncExecNote() {
		execNoteDraft = selectedReport?.executive_note ?? '';
	}

	function selectReport(report: MarketingWeeklyReport) {
		viewingLive = false;
		selectedId = report.id;
		execNoteDraft = report.executive_note ?? '';
	}

	async function loadAll(preferredId?: string | null) {
		loading = true;
		try {
			const [ov, listRes] = await Promise.all([
				api.getMarketingOverview(),
				api.listMarketingReports({
					channel: channelFilter !== 'all' ? channelFilter : undefined,
					limit: 50
				})
			]);
			overview = ov;
			reports = listRes.items;
			if (preferredId && reports.some((r) => r.id === preferredId)) {
				selectedId = preferredId;
				viewingLive = false;
			} else if (selectedId && reports.some((r) => r.id === selectedId)) {
				viewingLive = false;
			} else if (reports.length > 0) {
				selectedId = reports[0].id;
				viewingLive = false;
			} else {
				selectedId = null;
				viewingLive = true;
			}
			syncExecNote();
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memuat data Divisi Marketing');
		} finally {
			loading = false;
		}
	}

	function openGenerateModal() {
		genStart = formatDateInput(-6);
		genEnd = formatDateInput(0);
		genChannel = 'all';
		genFocus = '';
		genNotifyInbox = true;
		showManualMetrics = false;
		manReach = '';
		manImpressions = '';
		manFollowersTotal = '';
		manFollowersDelta = '';
		manProfileVisits = '';
		manLikes = '';
		manComments = '';
		manSaves = '';
		manShares = '';
		manDmInquiries = '';
		manExtraNotes = '';
		showGenerateModal = true;
	}

	async function handleGenerate(e: SubmitEvent) {
		e.preventDefault();
		generating = true;
		try {
			const manual: Record<string, unknown> = {};
			const entries: [string, number | undefined][] = [
				['reach', parseOptInt(manReach)],
				['impressions', parseOptInt(manImpressions)],
				['followers_total', parseOptInt(manFollowersTotal)],
				['followers_delta', parseOptInt(manFollowersDelta)],
				['profile_visits', parseOptInt(manProfileVisits)],
				['likes', parseOptInt(manLikes)],
				['comments', parseOptInt(manComments)],
				['saves', parseOptInt(manSaves)],
				['shares', parseOptInt(manShares)],
				['dm_inquiries', parseOptInt(manDmInquiries)]
			];
			let hasManual = false;
			for (const [k, v] of entries) {
				if (v !== undefined) {
					manual[k] = v;
					hasManual = true;
				}
			}
			if (manExtraNotes.trim()) {
				manual.extra_notes = manExtraNotes.trim();
				hasManual = true;
			}

			const created = await api.generateMarketingReport({
				period_start: genStart || undefined,
				period_end: genEnd || undefined,
				channel: genChannel,
				custom_focus: genFocus.trim() || undefined,
				manual_metrics: hasManual ? manual : undefined,
				notify_inbox: genNotifyInbox
			});
			showGenerateModal = false;
			toast.success(
				created.llm_used
					? `Laporan ${created.week_label} dibuat via LLM (${created.llm_model ?? 'API'})!`
					: `Laporan ${created.week_label} dibuat (fallback deterministik — isi LLM_API_KEY untuk analisis AI penuh).`
			);
			await Promise.all([loadAll(created.id), inbox.refresh()]);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal membuat laporan mingguan');
		} finally {
			generating = false;
		}
	}

	async function updateReportStatus(status: MarketingReportStatus) {
		if (!selectedReport) return;
		busyAction = true;
		try {
			const updated = await api.updateMarketingReport(selectedReport.id, {
				status,
				executive_note: execNoteDraft.trim() || null
			});
			toast.success(
				status === 'acknowledged'
					? 'Laporan mingguan Marketing sudah di-ACC!'
					: 'Permintaan revisi dikirim ke tim Marketing.'
			);
			await Promise.all([loadAll(updated.id), inbox.refresh()]);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memperbarui status laporan');
		} finally {
			busyAction = false;
		}
	}

	async function confirmDelete() {
		if (!deleteTarget) return;
		busyAction = true;
		try {
			await api.deleteMarketingReport(deleteTarget.id);
			toast.success(`Laporan ${deleteTarget.week_label} dihapus.`);
			const removedId = deleteTarget.id;
			deleteTarget = null;
			if (selectedId === removedId) selectedId = null;
			await Promise.all([loadAll(), inbox.refresh()]);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal menghapus laporan');
		} finally {
			busyAction = false;
		}
	}

	async function copyShortNote() {
		if (!selectedReport) return;
		const text = `[Marketing ${selectedReport.week_label}] ${selectedReport.title}\n\nNote Singkat: ${selectedReport.short_note}\n\nRingkasan:\n${selectedReport.executive_summary}`;
		if (await copyToClipboard(text)) {
			copiedNote = true;
			toast.success('Ringkasan & note singkat disalin ke clipboard');
			setTimeout(() => (copiedNote = false), 1800);
		}
	}

	let lastQueryReport: string | null | undefined = undefined;

	$effect(() => {
		const targetReport = page.url.searchParams.get('report');
		if (targetReport === lastQueryReport) return;
		lastQueryReport = targetReport;
		if (targetReport && reports.some((r) => r.id === targetReport)) {
			selectedId = targetReport;
			viewingLive = false;
			syncExecNote();
			return;
		}
		loadAll(targetReport);
	});
</script>

<svelte:head>
	<title>Marketing — diformat.id Executive Dashboard</title>
</svelte:head>

<div class="space-y-6">
	<!-- Header -->
	<div class="flex flex-col lg:flex-row lg:items-end justify-between gap-4">
		<div class="space-y-2">
			<div class="flex flex-wrap items-center gap-2">
				<span class="pill-label pill-cobalt">
					<Megaphone class="h-3.5 w-3.5" />
					Divisi Marketing · Analitik &amp; Laporan Mingguan
				</span>

				{#if overview}
					<span
						class="inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[10px] font-extrabold uppercase tracking-[0.06em]"
						style={overview.llm_configured
							? 'background-color: var(--success-soft); color: var(--success);'
							: 'background-color: #FEF08A; color: #0F172A;'}
					>
						<Bot class="h-3 w-3" />
						{overview.llm_configured
							? `LLM API: ${overview.llm_model}`
							: 'LLM Fallback (Set LLM_API_KEY)'}
					</span>

					<span
						class="inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[10px] font-extrabold uppercase tracking-[0.06em]"
						style="background-color: var(--bg-subtle); color: var(--ink-secondary);"
					>
						<Calendar class="h-3 w-3" />
						{overview.schedule.enabled
							? `Auto: ${overview.schedule.wib_label}`
							: 'Auto-Mingguan Nonaktif'}
					</span>

					{#if overview.instagram_connected}
						<span
							class="inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[10px] font-extrabold"
							style="background-color: var(--accent-soft); color: var(--accent-text);"
						>
							<Camera class="h-3 w-3" />
							@{overview.instagram_username}
						</span>
					{/if}
				{/if}
			</div>

			<h1 class="text-3xl sm:text-4xl font-extrabold tracking-[-0.03em] leading-[1.1]" style="color: var(--ink-primary);">
				Laporan kinerja dari <span class="stabilo-mark">Marketing.</span>
			</h1>
			<p class="text-sm max-w-2xl" style="color: var(--ink-muted);">
				Setiap minggu Divisi Marketing merangkum performa media sosial, data analisis pertumbuhan, dan note singkat berbasis API LLM yang siap kamu cek &amp; ACC.
			</p>
		</div>

		<div class="flex flex-wrap items-center gap-2 shrink-0">
			<button type="button" onclick={() => loadAll()} class="btn-ghost" disabled={loading}>
				<RefreshCw class="h-4 w-4 {loading ? 'animate-spin' : ''}" />
				Refresh
			</button>
			<button type="button" onclick={openGenerateModal} class="btn-cobalt">
				<Sparkles class="h-4 w-4" />
				Buat Laporan Mingguan
			</button>
		</div>
	</div>

	<!-- KPI Snapshot Cards -->
	{#if activeMetrics}
		<div class="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-4 gap-4">
			<div class="paper-card p-4 space-y-1.5">
				<div class="flex items-center justify-between text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
					<span>Konten Tayang</span>
					<Megaphone class="h-4 w-4 text-[#2563EB] dark:text-[#93C5FD]" />
				</div>
				<p class="text-2xl font-extrabold tabular-nums" style="color: var(--ink-primary);">
					{activeMetrics.posts_published}
					<span class="text-xs font-semibold" style="color: var(--ink-muted);">post</span>
				</p>
				<p class="text-[11px]" style="color: var(--ink-secondary);">
					{activeMetrics.posts_created} draft baru · {activeMetrics.carousels_ready} ready · {activeMetrics.carousels_in_review} review
				</p>
			</div>

			<div class="paper-card p-4 space-y-1.5">
				<div class="flex items-center justify-between text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
					<span>Reach &amp; Engagement</span>
					<Eye class="h-4 w-4 text-[#2563EB] dark:text-[#93C5FD]" />
				</div>
				<p class="text-2xl font-extrabold tabular-nums" style="color: var(--ink-primary);">
					{activeMetrics.reach !== null ? activeMetrics.reach.toLocaleString('id-ID') : '—'}
					<span class="text-xs font-extrabold" style="color: var(--accent-text);">
						ER {activeMetrics.engagement_rate_pct.toFixed(2)}%
					</span>
				</p>
				<p class="text-[11px]" style="color: var(--ink-secondary);">
					{activeMetrics.likes} likes · {activeMetrics.comments} komentar · {activeMetrics.saves} saves · {activeMetrics.shares} shares
				</p>
			</div>

			<div class="paper-card p-4 space-y-1.5">
				<div class="flex items-center justify-between text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
					<span>Followers &amp; DM</span>
					<Users class="h-4 w-4 text-[#2563EB] dark:text-[#93C5FD]" />
				</div>
				<p class="text-2xl font-extrabold tabular-nums" style="color: var(--ink-primary);">
					{activeMetrics.followers_total !== null
						? activeMetrics.followers_total.toLocaleString('id-ID')
						: '—'}
					{#if activeMetrics.followers_delta !== null}
						<span class="text-xs font-extrabold {activeMetrics.followers_delta >= 0 ? 'text-emerald-600 dark:text-emerald-400' : 'text-red-500'}">
							{activeMetrics.followers_delta >= 0 ? '+' : ''}{activeMetrics.followers_delta}
						</span>
					{/if}
				</p>
				<p class="text-[11px]" style="color: var(--ink-secondary);">
					{activeMetrics.dm_inquiries} DM masuk · {activeMetrics.profile_visits ?? '—'} kunjungan profil
				</p>
			</div>

			<div class="paper-card p-4 space-y-1.5">
				<div class="flex items-center justify-between text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
					<span>Dampak ke Order</span>
					<TrendingUp class="h-4 w-4 text-emerald-500" />
				</div>
				<p class="text-2xl font-extrabold tabular-nums" style="color: var(--ink-primary);">
					{activeMetrics.orders_incoming}
					<span class="text-xs font-semibold" style="color: var(--ink-muted);">order</span>
				</p>
				<p class="text-[11px]" style="color: var(--ink-secondary);">
					{activeMetrics.orders_completed} ACC · {formatIdr(activeMetrics.orders_revenue_idr)} · {activeMetrics.research_ideas_created} ide riset
				</p>
			</div>
		</div>
	{/if}

	<!-- Main Master-Detail Grid -->
	<div class="grid grid-cols-1 lg:grid-cols-12 gap-5 items-start">
		<!-- Left Archive Column -->
		<aside class="lg:col-span-4 paper-card p-4 space-y-3">
			<div class="flex items-center justify-between gap-2">
				<h2 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
					Arsip Mingguan ({reports.length})
				</h2>
				<select
					class="archival-input text-xs py-1 px-2 w-auto"
					bind:value={channelFilter}
					onchange={() => loadAll()}
				>
					<option value="all">Semua Kanal</option>
					<option value="instagram">Instagram</option>
					<option value="tiktok">TikTok</option>
					<option value="threads">Threads</option>
				</select>
			</div>

			<button
				type="button"
				onclick={() => (viewingLive = true)}
				class="w-full text-left rounded-xl border p-3 transition-colors cursor-pointer"
				style="background-color: {viewingLive ? 'var(--accent-soft)' : 'var(--bg-elevated)'}; border-color: {viewingLive ? '#2563EB' : 'var(--border-hairline)'};"
			>
				<div class="flex items-center justify-between gap-2">
					<span class="text-xs font-extrabold" style="color: var(--ink-primary);">
						Snapshot Live (7 Hari)
					</span>
					<span class="rounded-full px-2 py-0.5 text-[9.5px] font-extrabold uppercase" style="background-color: var(--accent-soft); color: var(--accent-text);">
						Real-time
					</span>
				</div>
				<p class="text-[11px] mt-0.5" style="color: var(--ink-muted);">
					Telemetri berjalan sebelum digenerate jadi laporan resmi.
				</p>
			</button>

			{#if loading && reports.length === 0}
				<p class="py-6 text-center text-xs" style="color: var(--ink-muted);">Memuat arsip laporan...</p>
			{:else if reports.length === 0}
				<div class="rounded-xl border border-dashed py-8 px-4 text-center space-y-2" style="border-color: var(--border-strong);">
					<BarChart3 class="h-6 w-6 mx-auto opacity-50" style="color: var(--ink-muted);" />
					<p class="text-xs font-bold" style="color: var(--ink-primary);">
						Belum ada laporan mingguan
					</p>
					<p class="text-[11px]" style="color: var(--ink-muted);">
						Klik <strong>Buat Laporan Mingguan</strong> untuk menyusun summary pertama pakai API LLM.
					</p>
				</div>
			{:else}
				<div class="space-y-2 max-h-[34rem] overflow-y-auto pr-0.5">
					{#each reports as rep (rep.id)}
						<button
							type="button"
							onclick={() => selectReport(rep)}
							class="w-full text-left rounded-xl border p-3 space-y-1.5 transition-colors cursor-pointer"
							style="background-color: {!viewingLive && selectedReport?.id === rep.id ? 'var(--accent-soft)' : 'var(--bg-elevated)'}; border-color: {!viewingLive && selectedReport?.id === rep.id ? '#2563EB' : 'var(--border-hairline)'};"
						>
							<div class="flex items-center justify-between gap-2">
								<span class="font-mono text-xs font-extrabold" style="color: var(--ink-primary);">
									{rep.week_label}
								</span>
								<span
									class="rounded-full px-2 py-0.5 text-[9px] font-extrabold uppercase tracking-[0.04em]"
									style={reportStatusMeta(rep.status).style}
								>
									{reportStatusMeta(rep.status).label}
								</span>
							</div>
							<p class="text-xs font-bold line-clamp-2" style="color: var(--ink-primary);">
								{rep.title}
							</p>
							<div class="flex flex-wrap items-center gap-1.5 text-[10px]" style="color: var(--ink-muted);">
								<span>{channelBadgeLabel(rep.channel)}</span>
								<span>·</span>
								<span>{rep.llm_used ? 'LLM API' : 'Fallback'}</span>
								<span>·</span>
								<span>{formatRelativeTime(rep.created_at)}</span>
							</div>
						</button>
					{/each}
				</div>
			{/if}
		</aside>

		<!-- Right Detail Column -->
		<section class="lg:col-span-8 space-y-5">
			{#if selectedReport}
				<!-- Note Singkat Eksekutif (Stabilo Highlight) -->
				<article class="rounded-2xl border border-[#FDE047] bg-[#FEF08A] text-[#0F172A] p-5 space-y-2.5 shadow-sm">
					<div class="flex flex-wrap items-center justify-between gap-2">
						<div class="flex items-center gap-2">
							<span class="rounded-full bg-[#0F172A] text-[#FEF08A] px-2.5 py-0.5 text-[10px] font-extrabold uppercase tracking-[0.06em]">
								Note Singkat Eksekutif
							</span>
							<span class="font-mono text-[11px] font-bold opacity-80">
								{selectedReport.week_label} · {channelBadgeLabel(selectedReport.channel)}
							</span>
						</div>
						<button
							type="button"
							onclick={copyShortNote}
							class="inline-flex items-center gap-1 rounded-lg border border-[#0F172A]/20 bg-white/70 px-2.5 py-1 text-xs font-bold hover:bg-white cursor-pointer"
						>
							{#if copiedNote}
								<Check class="h-3.5 w-3.5 text-emerald-600" />
								Disalin
							{:else}
								<Copy class="h-3.5 w-3.5" />
								Salin Ringkasan
							{/if}
						</button>
					</div>
					<p class="text-sm sm:text-base font-extrabold leading-snug">
						"{selectedReport.short_note}"
					</p>
				</article>

				<!-- Summary Card -->
				<article class="paper-card p-5 space-y-3">
					<div class="flex flex-wrap items-center justify-between gap-2">
						<div class="space-y-0.5">
							<h2 class="text-lg font-extrabold tracking-tight" style="color: var(--ink-primary);">
								{selectedReport.title}
							</h2>
							<p class="text-xs" style="color: var(--ink-muted);">
								Periode {formatShortDate(selectedReport.period_start)} – {formatShortDate(selectedReport.period_end)}
								· Sumber: <strong>{sourceBadgeLabel(selectedReport.data_source)}</strong>
							</p>
						</div>
						<div class="flex items-center gap-1.5">
							<span
								class="rounded-full px-2.5 py-0.5 text-[10px] font-extrabold uppercase"
								style={selectedReport.llm_used
									? 'background-color: var(--success-soft); color: var(--success);'
									: 'background-color: var(--bg-subtle); color: var(--ink-secondary);'}
							>
								{selectedReport.llm_used
									? `LLM: ${selectedReport.llm_model ?? 'API'}`
									: 'Deterministik'}
							</span>
							<span
								class="rounded-full px-2.5 py-0.5 text-[10px] font-extrabold uppercase"
								style={reportStatusMeta(selectedReport.status).style}
							>
								{reportStatusMeta(selectedReport.status).label}
							</span>
						</div>
					</div>
					<p class="text-sm leading-relaxed" style="color: var(--ink-secondary);">
						{selectedReport.executive_summary}
					</p>
					{#if selectedReport.custom_focus}
						<p class="text-xs rounded-lg px-3 py-2 border" style="background-color: var(--bg-elevated); border-color: var(--border-hairline); color: var(--ink-secondary);">
							<strong>Fokus Executive:</strong> {selectedReport.custom_focus}
						</p>
					{/if}
				</article>
			{:else if overview}
				<article class="paper-card p-5 space-y-2">
					<h2 class="text-base font-extrabold" style="color: var(--ink-primary);">
						Snapshot Live 7 Hari Terakhir ({formatShortDate(overview.live_period_start)} – {formatShortDate(overview.live_period_end)})
					</h2>
					<p class="text-xs leading-relaxed" style="color: var(--ink-secondary);">
						Data ini diambil langsung dari antrean carousel, order masuk, ide riset, dan insight Instagram Unified Login (jika terhubung). Klik <strong>Buat Laporan Mingguan</strong> untuk menganalisisnya lewat API LLM dan menyimpannya ke arsip.
					</p>
				</article>
			{/if}

			<!-- Charts Row -->
			{#if activeMetrics}
				<div class="grid grid-cols-1 md:grid-cols-12 gap-4">
					<div class="md:col-span-7 paper-card p-5 space-y-3">
						<div class="flex items-center justify-between">
							<h3 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
								Tren Aktivitas 7 Hari
							</h3>
							<span class="text-[10.5px]" style="color: var(--ink-muted);">
								Post · Order · Interaksi
							</span>
						</div>
						<div class="h-36 flex items-end gap-2 pt-2">
							{#each activeMetrics.daily_trend as pt (pt.date)}
								<div class="flex-1 h-full flex flex-col items-center justify-end gap-1.5 min-w-0">
									<div
										class="w-full max-w-[2.2rem] rounded-t-md transition-all"
										style="height: {dailyBarPercent(pt.posts_published, pt.orders_received, pt.interactions)}%; background-color: {pt.posts_published > 0 || pt.orders_received > 0 ? '#2563EB' : 'var(--border-strong)'};"
										title="{pt.date}: {pt.posts_published} post, {pt.orders_received} order, {pt.interactions} interaksi"
									></div>
									<span class="font-mono text-[9.5px] truncate" style="color: var(--ink-muted);">
										{pt.label}
									</span>
								</div>
							{/each}
						</div>
					</div>

					<div class="md:col-span-5 paper-card p-5 space-y-3">
						<h3 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
							Distribusi Pilar Konten
						</h3>
						{#if activeMetrics.category_breakdown.length === 0}
							<p class="text-xs py-6 text-center" style="color: var(--ink-muted);">
								Belum ada data kategori carousel.
							</p>
						{:else}
							<div class="space-y-2.5">
								{#each activeMetrics.category_breakdown as cat (cat.category)}
									<div class="space-y-1">
										<div class="flex items-center justify-between text-xs">
											<span class="font-semibold truncate" style="color: var(--ink-primary);">
												{cat.category}
											</span>
											<span class="font-mono text-[11px] font-bold tabular-nums" style="color: var(--ink-muted);">
												{cat.count}
											</span>
										</div>
										<div class="h-1.5 w-full rounded-full overflow-hidden" style="background-color: var(--bg-subtle);">
											<div
												class="h-full rounded-full"
												style="width: {categoryPercent(cat.count)}%; background-color: #2563EB;"
											></div>
										</div>
									</div>
								{/each}
							</div>
						{/if}
					</div>
				</div>
			{/if}

			{#if selectedReport}
				<!-- Data Analisis Points -->
				<div class="paper-card p-5 space-y-3.5">
					<h3 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
						Data Analisis ({selectedReport.analysis_points.length})
					</h3>
					<div class="grid grid-cols-1 md:grid-cols-2 gap-3">
						{#each selectedReport.analysis_points as point, idx (idx)}
							<div class="rounded-xl border p-3.5 space-y-2" style="background-color: var(--bg-elevated); border-color: var(--border-hairline);">
								<div class="flex items-center justify-between gap-2">
									<span class="text-xs font-extrabold" style="color: var(--ink-primary);">
										{point.area}
									</span>
									<span
										class="rounded-full px-2 py-0.5 text-[9.5px] font-extrabold uppercase shrink-0"
										style={impactMeta(point.impact).style}
									>
										{impactMeta(point.impact).label}
									</span>
								</div>
								<p class="text-xs leading-relaxed" style="color: var(--ink-secondary);">
									{point.finding}
								</p>
								{#if point.metric_highlight}
									<span class="inline-flex items-center gap-1 rounded-md px-2 py-0.5 font-mono text-[10.5px] font-bold" style="background-color: var(--accent-soft); color: var(--accent-text);">
										{point.metric_highlight}
									</span>
								{/if}
							</div>
						{/each}
					</div>
				</div>

				<!-- Action Items & Top Content -->
				<div class="grid grid-cols-1 md:grid-cols-2 gap-4">
					<div class="paper-card p-5 space-y-3">
						<div class="flex items-center gap-2">
							<Target class="h-4 w-4 text-[#2563EB] dark:text-[#93C5FD]" />
							<h3 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
								Rekomendasi Minggu Depan
							</h3>
						</div>
						<ul class="space-y-2 text-xs leading-relaxed" style="color: var(--ink-secondary);">
							{#each selectedReport.action_items as item, idx (idx)}
								<li class="flex items-start gap-2">
									<span class="font-mono text-[10px] font-extrabold rounded px-1.5 py-0.5 shrink-0 mt-0.5" style="background-color: var(--accent-soft); color: var(--accent-text);">
										{idx + 1}
									</span>
									<span>{item}</span>
								</li>
							{/each}
						</ul>
					</div>

					<div class="paper-card p-5 space-y-3">
						<div class="flex items-center gap-2">
							<Heart class="h-4 w-4 text-[#2563EB] dark:text-[#93C5FD]" />
							<h3 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
								Sorotan Konten
							</h3>
						</div>
						{#if selectedReport.top_content.length === 0}
							<p class="text-xs" style="color: var(--ink-muted);">
								Belum ada konten unggulan yang tercatat pada periode ini.
							</p>
						{:else}
							<div class="space-y-2.5">
								{#each selectedReport.top_content as tc, idx (idx)}
									<div class="rounded-xl border p-3 space-y-1" style="background-color: var(--bg-elevated); border-color: var(--border-hairline);">
										<div class="flex items-start justify-between gap-2">
											<p class="text-xs font-extrabold" style="color: var(--ink-primary);">
												{tc.title}
											</p>
											<span class="rounded px-1.5 py-0.5 text-[9.5px] font-bold shrink-0" style="background-color: var(--accent-soft); color: var(--accent-text);">
												{tc.metric_label}
											</span>
										</div>
										<p class="text-[11px]" style="color: var(--ink-secondary);">
											<strong>{tc.format}</strong> — {tc.insight}
										</p>
										{#if tc.permalink}
											<a
												href={tc.permalink}
												target="_blank"
												rel="noopener noreferrer"
												class="inline-flex items-center gap-1 text-[11px] font-bold underline"
												style="color: var(--accent-text);"
											>
												Buka Post <ExternalLink class="h-3 w-3" />
											</a>
										{/if}
									</div>
								{/each}
							</div>
						{/if}
					</div>
				</div>

				<!-- Executive Feedback & ACC Bar -->
				<div class="paper-card p-5 space-y-3">
					<div class="flex items-center justify-between gap-2">
						<div class="flex items-center gap-2">
							<MessageCircle class="h-4 w-4 text-[#2563EB] dark:text-[#93C5FD]" />
							<h3 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
								Arahan Executive &amp; Status ACC
							</h3>
						</div>
						{#if selectedReport.acknowledged_at}
							<span class="text-[11px]" style="color: var(--ink-muted);">
								Di-ACC {formatRelativeTime(selectedReport.acknowledged_at)}
							</span>
						{/if}
					</div>

					<textarea
						rows="2"
						bind:value={execNoteDraft}
						placeholder="Tulis catatan arahan untuk minggu depan atau alasan revisi..."
						class="archival-input text-xs"
					></textarea>

					<div class="flex flex-wrap items-center justify-between gap-2">
						<button
							type="button"
							onclick={() => (deleteTarget = selectedReport)}
							disabled={busyAction}
							class="btn-danger text-xs"
						>
							<Trash2 class="h-3.5 w-3.5" />
							Hapus Laporan
						</button>

						<div class="flex flex-wrap items-center gap-2">
							<button
								type="button"
								onclick={() => updateReportStatus('revision_requested')}
								disabled={busyAction}
								class="btn-ghost text-xs"
							>
								<AlertTriangle class="h-3.5 w-3.5 text-amber-500" />
								Minta Revisi
							</button>
							<button
								type="button"
								onclick={() => updateReportStatus('acknowledged')}
								disabled={busyAction}
								class="btn-cobalt text-xs"
							>
								<CheckCircle2 class="h-3.5 w-3.5" />
								ACC &amp; Tandai Dibaca
							</button>
						</div>
					</div>
				</div>
			{/if}
		</section>
	</div>
</div>

<!-- Generate Weekly Report Modal -->
{#if showGenerateModal}
	<div class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-[#0F172A]/60 backdrop-blur-xs">
		<div class="paper-card w-full max-w-2xl max-h-[90vh] overflow-y-auto" role="dialog" aria-modal="true" aria-labelledby="gen-mkt-title">
			<div class="sticky top-0 z-10 flex items-center justify-between px-6 py-4 border-b" style="background-color: var(--bg-surface); border-color: var(--border-hairline);">
				<div>
					<h2 id="gen-mkt-title" class="text-lg font-extrabold" style="color: var(--ink-primary);">
						Buat Laporan Mingguan Marketing
					</h2>
					<p class="text-xs" style="color: var(--ink-muted);">
						Menggabungkan telemetri internal, insight IG Unified Login (jika aktif), &amp; analisis API LLM.
					</p>
				</div>
				<button type="button" onclick={() => (showGenerateModal = false)} class="btn-ghost p-2" aria-label="Tutup modal">
					<X class="h-4 w-4" />
				</button>
			</div>

			<form onsubmit={handleGenerate} class="p-6 space-y-4">
				<div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
					<div>
						<label for="gen-start" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
							Mulai Periode
						</label>
						<input id="gen-start" type="date" class="archival-input text-xs" bind:value={genStart} />
					</div>
					<div>
						<label for="gen-end" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
							Akhir Periode
						</label>
						<input id="gen-end" type="date" class="archival-input text-xs" bind:value={genEnd} />
					</div>
					<div>
						<label for="gen-channel" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
							Kanal Sosial Media
						</label>
						<select id="gen-channel" class="archival-input text-xs" bind:value={genChannel}>
							<option value="all">Semua Kanal</option>
							<option value="instagram">Instagram</option>
							<option value="tiktok">TikTok</option>
							<option value="threads">Threads</option>
						</select>
					</div>
				</div>

				<div>
					<label for="gen-focus" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
						Fokus Analisis untuk LLM (Opsional)
					</label>
					<textarea
						id="gen-focus"
						rows="2"
						class="archival-input text-xs"
						bind:value={genFocus}
						placeholder="Mis. Evaluasi performa konten PKL minggu ini dan apakah mendorong DM order..."
					></textarea>
				</div>

				<div class="border-t pt-3" style="border-color: var(--border-hairline);">
					<button
						type="button"
						onclick={() => (showManualMetrics = !showManualMetrics)}
						class="inline-flex items-center gap-1.5 text-xs font-bold hover:underline"
						style="color: var(--accent-text);"
					>
						<Plus class="h-3.5 w-3.5" />
						{showManualMetrics
							? 'Sembunyikan Metrik Manual / Cross-Platform'
							: 'Tambah / Override Metrik Manual (TikTok, Threads, IG Insights)'}
					</button>

					{#if showManualMetrics}
						<div class="mt-3 grid grid-cols-2 sm:grid-cols-3 gap-3 rounded-xl border p-4" style="background-color: var(--bg-elevated); border-color: var(--border-hairline);">
							<div>
								<label for="m-reach" class="block text-[10px] font-bold uppercase mb-1" style="color: var(--ink-muted);">Reach</label>
								<input id="m-reach" type="number" min="0" class="archival-input text-xs" bind:value={manReach} placeholder="mis. 18400" />
							</div>
							<div>
								<label for="m-imp" class="block text-[10px] font-bold uppercase mb-1" style="color: var(--ink-muted);">Impressions</label>
								<input id="m-imp" type="number" min="0" class="archival-input text-xs" bind:value={manImpressions} placeholder="mis. 24200" />
							</div>
							<div>
								<label for="m-pv" class="block text-[10px] font-bold uppercase mb-1" style="color: var(--ink-muted);">Profile Visits</label>
								<input id="m-pv" type="number" min="0" class="archival-input text-xs" bind:value={manProfileVisits} placeholder="mis. 640" />
							</div>
							<div>
								<label for="m-ft" class="block text-[10px] font-bold uppercase mb-1" style="color: var(--ink-muted);">Followers Total</label>
								<input id="m-ft" type="number" min="0" class="archival-input text-xs" bind:value={manFollowersTotal} placeholder="mis. 12450" />
							</div>
							<div>
								<label for="m-fd" class="block text-[10px] font-bold uppercase mb-1" style="color: var(--ink-muted);">Followers +/-</label>
								<input id="m-fd" type="number" class="archival-input text-xs" bind:value={manFollowersDelta} placeholder="mis. 185" />
							</div>
							<div>
								<label for="m-dm" class="block text-[10px] font-bold uppercase mb-1" style="color: var(--ink-muted);">DM Inquiries</label>
								<input id="m-dm" type="number" min="0" class="archival-input text-xs" bind:value={manDmInquiries} placeholder="mis. 34" />
							</div>
							<div>
								<label for="m-likes" class="block text-[10px] font-bold uppercase mb-1" style="color: var(--ink-muted);">Likes</label>
								<input id="m-likes" type="number" min="0" class="archival-input text-xs" bind:value={manLikes} />
							</div>
							<div>
								<label for="m-comments" class="block text-[10px] font-bold uppercase mb-1" style="color: var(--ink-muted);">Comments</label>
								<input id="m-comments" type="number" min="0" class="archival-input text-xs" bind:value={manComments} />
							</div>
							<div>
								<label for="m-saves" class="block text-[10px] font-bold uppercase mb-1" style="color: var(--ink-muted);">Saves</label>
								<input id="m-saves" type="number" min="0" class="archival-input text-xs" bind:value={manSaves} />
							</div>
							<div>
								<label for="m-shares" class="block text-[10px] font-bold uppercase mb-1" style="color: var(--ink-muted);">Shares</label>
								<input id="m-shares" type="number" min="0" class="archival-input text-xs" bind:value={manShares} />
							</div>
							<div class="col-span-2">
								<label for="m-notes" class="block text-[10px] font-bold uppercase mb-1" style="color: var(--ink-muted);">Catatan Lapangan Tim</label>
								<input id="m-notes" type="text" class="archival-input text-xs" bind:value={manExtraNotes} placeholder="Konten tips margin paling banyak di-save mahasiswa..." />
							</div>
						</div>
					{/if}
				</div>

				<label class="inline-flex items-center gap-2 text-xs cursor-pointer select-none" style="color: var(--ink-secondary);">
					<input type="checkbox" bind:checked={genNotifyInbox} class="rounded border-[#94A3B8] accent-[#2563EB]" />
					<span>Kirim notifikasi ke lonceng kanan atas &amp; Pusat Persetujuan</span>
				</label>

				<div class="flex justify-end gap-2 pt-3 border-t" style="border-color: var(--border-hairline);">
					<button type="button" onclick={() => (showGenerateModal = false)} class="btn-ghost" disabled={generating}>
						Batal
					</button>
					<button type="submit" class="btn-cobalt" disabled={generating}>
						<Sparkles class="h-4 w-4" />
						{generating ? 'Menganalisis via LLM...' : 'Generate Laporan'}
					</button>
				</div>
			</form>
		</div>
	</div>
{/if}

{#if deleteTarget}
	<div class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-[#0F172A]/60 backdrop-blur-xs">
		<div class="paper-card max-w-md w-full p-6 space-y-4" role="dialog" aria-modal="true">
			<h2 class="text-lg font-extrabold" style="color: var(--ink-primary);">
				Hapus Laporan Mingguan?
			</h2>
			<p class="text-sm" style="color: var(--ink-secondary);">
				Laporan <strong>{deleteTarget.week_label}</strong> ({deleteTarget.title}) akan dihapus permanen beserta notifikasi terkaitnya.
			</p>
			<div class="flex justify-end gap-2 pt-2">
				<button type="button" onclick={() => (deleteTarget = null)} class="btn-ghost">
					Batal
				</button>
				<button type="button" onclick={confirmDelete} disabled={busyAction} class="btn-danger">
					<Trash2 class="h-4 w-4" />
					Ya, Hapus
				</button>
			</div>
		</div>
	</div>
{/if}
