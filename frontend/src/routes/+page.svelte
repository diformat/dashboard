<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { api } from '#lib/api.ts';
	import { formatBytes, formatRelativeTime, isScheduleOverdue } from '#lib/format.ts';
	import type { Carousel, CarouselDetail, CarouselStatus, StatsResponse } from '#lib/types.ts';
	import StatusBadge from '#lib/components/StatusBadge.svelte';
	import CreateCarouselModal from '#lib/components/CreateCarouselModal.svelte';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import {
		Plus,
		Search,
		RefreshCw,
		Layers,
		Calendar,
		ImageOff,
		AlertTriangle,
		ArrowRight,
		SlidersHorizontal
	} from 'lucide-svelte';

	type TabKey = 'all' | CarouselStatus;

	let stats = $state<StatsResponse | null>(null);
	let items = $state<Carousel[]>([]);
	let total = $state(0);
	let loading = $state(true);
	let activeTab = $state<TabKey>('all');
	let searchQuery = $state('');
	let categoryFilter = $state('');
	let sortBy = $state('updated_desc');
	let showCreateModal = $state(false);
	let searchTimer: ReturnType<typeof setTimeout> | null = null;

	const TABS: { key: TabKey; label: string }[] = [
		{ key: 'all', label: 'Semua' },
		{ key: 'draft', label: 'Draft' },
		{ key: 'in_review', label: 'In Review' },
		{ key: 'ready', label: 'Ready' },
		{ key: 'publishing', label: 'Publishing' },
		{ key: 'published', label: 'Published' },
		{ key: 'failed', label: 'Failed' },
		{ key: 'archived', label: 'Archived' }
	];

	function tabCount(key: TabKey): number {
		if (!stats) return 0;
		if (key === 'all') return stats.total_carousels;
		return stats.by_status[key] ?? 0;
	}

	async function loadData() {
		loading = true;
		try {
			const [s, list] = await Promise.all([
				api.stats(),
				api.listCarousels({
					status: activeTab === 'all' ? undefined : activeTab,
					q: searchQuery.trim() || undefined,
					category: categoryFilter.trim() || undefined,
					sort: sortBy,
					limit: 60
				})
			]);
			stats = s;
			items = list.items;
			total = list.total;
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memuat antrean carousel');
		} finally {
			loading = false;
		}
	}

	function selectTab(tab: TabKey) {
		activeTab = tab;
		loadData();
	}

	function onSearchInput() {
		if (searchTimer) clearTimeout(searchTimer);
		searchTimer = setTimeout(() => {
			loadData();
		}, 280);
	}

	function handleCreated(detail: CarouselDetail) {
		showCreateModal = false;
		goto(`/carousels/${detail.id}`);
	}

	onMount(() => {
		loadData();
	});
</script>

<svelte:head>
	<title>Designer — diformat.id Executive Dashboard</title>
</svelte:head>

<div class="space-y-6">
	<!-- Page Heading (Cobalt Fold Hero style) -->
	<div class="flex flex-col sm:flex-row sm:items-end justify-between gap-4">
		<div class="space-y-2.5">
			<span class="pill-label pill-cobalt">
				Divisi Designer · Studio Carousel Instagram
			</span>
			<h1 class="text-3xl sm:text-4xl font-extrabold tracking-[-0.03em] leading-[1.1]" style="color: var(--ink-primary);">
				Meja kerja Designer, <span class="stabilo-mark">siap kamu ACC.</span>
			</h1>
			<p class="text-sm max-w-2xl leading-relaxed" style="color: var(--ink-muted);">
				Pantau setoran draft dari tim Designer, cek urutan slide &amp; jadwal, lalu ACC ke Ready supaya siap tayang di Instagram.
			</p>
		</div>
		<div class="flex items-center gap-2 shrink-0">
			<button type="button" onclick={loadData} class="btn-ghost" title="Refresh data">
				<RefreshCw class="h-4 w-4 {loading ? 'animate-spin' : ''}" />
				<span class="hidden sm:inline">Refresh</span>
			</button>
			<button type="button" onclick={() => (showCreateModal = true)} class="btn-cobalt">
				<Plus class="h-4 w-4" />
				New Carousel
			</button>
		</div>
	</div>

	<!-- Dark Ink Designer Pipeline Strip (adapted from Figma Section 03) -->
	{#if stats}
		<section
			class="rounded-2xl p-4 sm:p-5 border"
			style="background-color: var(--bg-dark-strip); border-color: var(--border-dark);"
			aria-label="Alur kerja tim Designer"
		>
			<div class="flex flex-wrap items-center justify-between gap-2 mb-3.5">
				<p class="text-[11px] font-bold uppercase tracking-[0.08em] text-[#93C5FD]">
					Alur Kerja Tim Designer · Menunggu ACC Manager
				</p>
				<p class="font-mono text-[11px] text-slate-300 tabular-nums">
					{stats.total_carousels} carousel • {stats.total_slides} slide • {formatBytes(stats.total_storage_bytes)}
				</p>
			</div>

			<div class="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-5 gap-2.5 sm:gap-3">
				<!-- 1. Draft Designer -->
				<button
					type="button"
					onclick={() => selectTab('draft')}
					class="text-left rounded-xl p-3.5 transition-all cursor-pointer border {activeTab === 'draft' ? 'ring-2 ring-[#93C5FD]' : 'hover:border-slate-500'}"
					style="background-color: var(--bg-dark-card); border-color: var(--border-dark);"
				>
					<div class="flex items-center justify-between gap-2">
						<span class="text-xs font-bold text-white">1. Draft Designer</span>
						<span class="text-lg font-extrabold tabular-nums text-white">{stats.by_status.draft}</span>
					</div>
					<p class="mt-1 text-[11px] text-slate-400">Draft dari Designer</p>
				</button>

				<!-- 2. Cek Manager (Stabilo Highlighted per Figma!) -->
				<button
					type="button"
					onclick={() => selectTab('in_review')}
					class="text-left rounded-xl p-3.5 transition-all cursor-pointer border {stats.by_status.in_review > 0
						? 'bg-[#FEF08A] border-[#FDE047] text-[#0F172A]'
						: 'bg-[#1E293B] border-[#334155] text-white hover:border-[#FEF08A]/70'} {activeTab === 'in_review' ? 'ring-2 ring-[#FEF08A] ring-offset-2 ring-offset-[#0F172A]' : ''}"
				>
					<div class="flex items-center justify-between gap-2">
						<span class="text-xs font-bold">2. Cek Manager</span>
						<span class="text-lg font-extrabold tabular-nums">{stats.by_status.in_review}</span>
					</div>
					<p class="mt-1 text-[11px] {stats.by_status.in_review > 0 ? 'text-[#0F172A]/80 font-medium' : 'text-[#FEF08A]/90'}">
						ACC ide &amp; slide
					</p>
				</button>

				<!-- 3. Siap Tayang (Cobalt Highlighted per Figma!) -->
				<button
					type="button"
					onclick={() => selectTab('ready')}
					class="text-left rounded-xl p-3.5 transition-all cursor-pointer border border-[#3B82F6] bg-[#2563EB] text-white hover:bg-[#1D4ED8] {activeTab === 'ready' ? 'ring-2 ring-[#93C5FD] ring-offset-2 ring-offset-[#0F172A]' : ''}"
				>
					<div class="flex items-center justify-between gap-2">
						<span class="text-xs font-bold">3. Siap Tayang</span>
						<span class="text-lg font-extrabold tabular-nums">{stats.by_status.ready}</span>
					</div>
					<p class="mt-1 text-[11px] text-blue-100">
						{stats.ready_due_count > 0 ? `${stats.ready_due_count} siap tayang sekarang` : 'Siap dijadwalkan tayang'}
					</p>
				</button>

				<!-- 4. Proses Post + Failed Alert -->
				<button
					type="button"
					onclick={() => selectTab(stats && stats.by_status.failed > 0 ? 'failed' : 'publishing')}
					class="text-left rounded-xl p-3.5 transition-all cursor-pointer border {activeTab === 'publishing' || activeTab === 'failed' ? 'ring-2 ring-[#93C5FD]' : 'hover:border-slate-500'}"
					style="background-color: var(--bg-dark-card); border-color: var(--border-dark);"
				>
					<div class="flex items-center justify-between gap-2">
						<span class="text-xs font-bold text-white">4. Proses Post</span>
						<span class="text-lg font-extrabold tabular-nums text-white">{stats.by_status.publishing}</span>
					</div>
					{#if stats.by_status.failed + stats.stuck_publishing_count > 0}
						<p class="mt-1 inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-bold bg-[#FEF2F2] text-[#DC2626]">
							<AlertTriangle class="h-3 w-3 shrink-0" />
							{stats.by_status.failed} failed • {stats.stuck_publishing_count} stuck
						</p>
					{:else}
						<p class="mt-1 text-[11px] text-slate-400">Export &amp; kirim IG</p>
					{/if}
				</button>

				<!-- 5. Sudah Tayang -->
				<button
					type="button"
					onclick={() => selectTab('published')}
					class="text-left rounded-xl p-3.5 transition-all cursor-pointer border col-span-2 sm:col-span-1 {activeTab === 'published' ? 'ring-2 ring-emerald-400' : 'hover:border-slate-500'}"
					style="background-color: var(--bg-dark-card); border-color: var(--border-dark);"
				>
					<div class="flex items-center justify-between gap-2">
						<span class="text-xs font-bold text-white">5. Sudah Tayang</span>
						<span class="text-lg font-extrabold tabular-nums text-emerald-400">{stats.by_status.published}</span>
					</div>
					<p class="mt-1 text-[11px] text-slate-400">Selesai tayang di IG</p>
				</button>
			</div>
		</section>
	{/if}

	<!-- Queue Container Card -->
	<div class="paper-card p-4 sm:p-5 space-y-5">
		<!-- Segmented Status Filter Pills -->
		<div class="flex items-center gap-1.5 overflow-x-auto no-scrollbar pb-1 border-b" style="border-color: var(--border-hairline);" role="tablist">
			{#each TABS as tab (tab.key)}
				<button
					type="button"
					role="tab"
					aria-selected={activeTab === tab.key}
					onclick={() => selectTab(tab.key)}
					class="segmented-pill mb-2 {activeTab === tab.key ? 'segmented-pill-active' : ''}"
				>
					<span>{tab.label}</span>
					<span
						class="rounded-full px-1.5 py-0.5 text-[10px] font-bold tabular-nums leading-none {activeTab === tab.key ? 'bg-white/20 text-white' : ''}"
						style={activeTab === tab.key
							? ''
							: 'background-color: var(--bg-subtle); color: var(--ink-muted);'}
					>
						{tabCount(tab.key)}
					</span>
				</button>
			{/each}
		</div>

		<!-- Filter Bar -->
		<div class="flex flex-col md:flex-row gap-2.5">
			<div class="relative flex-1">
				<Search class="h-4 w-4 absolute left-3 top-1/2 -translate-y-1/2 opacity-50 pointer-events-none" />
				<input
					type="search"
					class="archival-input pl-10 py-2 text-sm"
					placeholder="Cari judul, caption, catatan, atau kategori..."
					bind:value={searchQuery}
					oninput={onSearchInput}
				/>
			</div>
			<div class="flex gap-2">
				<input
					type="text"
					class="archival-input py-2 text-sm w-40"
					placeholder="Kategori..."
					bind:value={categoryFilter}
					oninput={onSearchInput}
				/>
				<div class="relative shrink-0">
					<SlidersHorizontal class="h-3.5 w-3.5 absolute left-3 top-1/2 -translate-y-1/2 opacity-50 pointer-events-none" />
					<select
						class="archival-input pl-9 py-2 text-sm pr-8"
						bind:value={sortBy}
						onchange={loadData}
						aria-label="Urutkan"
					>
						<option value="updated_desc">Terakhir Diubah</option>
						<option value="scheduled_asc">Jadwal Terdekat</option>
						<option value="created_desc">Terbaru Dibuat</option>
					</select>
				</div>
			</div>
		</div>

		<!-- Carousel Grid -->
		{#if loading && items.length === 0}
			<div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-4">
				{#each [1, 2, 3] as idx (idx)}
					<div class="rounded-xl border p-3 space-y-3 animate-pulse" style="border-color: var(--border-hairline);">
						<div class="rounded-lg aspect-[4/3]" style="background-color: var(--bg-subtle);"></div>
						<div class="h-4 rounded w-3/4" style="background-color: var(--bg-subtle);"></div>
						<div class="h-3 rounded w-1/2" style="background-color: var(--bg-subtle);"></div>
					</div>
				{/each}
			</div>
		{:else if items.length === 0}
			<div class="rounded-xl border border-dashed py-14 px-6 text-center" style="border-color: var(--border-strong);">
				<div class="mx-auto mb-3 h-12 w-12 rounded-xl flex items-center justify-center" style="background-color: var(--accent-soft); color: var(--accent-text);">
					<Layers class="h-6 w-6" />
				</div>
				<p class="text-base font-bold" style="color: var(--ink-primary);">
					Belum ada carousel di filter ini
				</p>
				<p class="mt-1 text-sm max-w-md mx-auto" style="color: var(--ink-muted);">
					Buat carousel baru lewat dashboard atau kirim lewat API <code class="font-mono text-xs px-1.5 py-0.5 rounded" style="background-color: var(--bg-subtle);">POST /api/v1/carousels</code> dari agent lu.
				</p>
				<button type="button" onclick={() => (showCreateModal = true)} class="btn-cobalt mt-4">
					<Plus class="h-4 w-4" />
					Buat Carousel Pertama
				</button>
			</div>
		{:else}
			<div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-4">
				{#each items as c (c.id)}
					<a
						href={`/carousels/${c.id}`}
						class="group rounded-xl border overflow-hidden flex flex-col paper-card-interactive"
						style="background-color: var(--bg-elevated); border-color: var(--border-hairline);"
					>
						<!-- Thumbnail -->
						<div class="relative aspect-[4/3] overflow-hidden flex items-center justify-center" style="background-color: var(--bg-subtle);">
							{#if c.slides[0]}
								<img
									src={c.slides[0].url}
									alt={c.slides[0].alt_text || c.title}
									class="h-full w-full object-cover transition-transform duration-300 group-hover:scale-[1.03]"
									loading="lazy"
								/>
							{:else}
								<div class="flex flex-col items-center gap-1.5" style="color: var(--ink-muted);">
									<ImageOff class="h-7 w-7 opacity-50" />
									<span class="text-xs font-medium">No slides</span>
								</div>
							{/if}

							<div class="absolute top-2.5 left-2.5">
								<StatusBadge status={c.status} overdue={isScheduleOverdue(c.scheduled_at, c.status)} />
							</div>
							<span class="absolute bottom-2.5 right-2.5 rounded-full bg-[#0F172A]/80 px-2.5 py-0.5 text-[11px] font-semibold text-white tabular-nums backdrop-blur-xs">
								{c.slides.length} slide
							</span>
						</div>

						<!-- Body -->
						<div class="p-4 flex-1 flex flex-col gap-2" style="background-color: var(--bg-surface);">
							<h3 class="text-[15px] font-bold leading-snug line-clamp-2" style="color: var(--ink-primary);">
								{c.title}
							</h3>

							{#if c.caption}
								<p class="text-xs leading-relaxed line-clamp-2" style="color: var(--ink-secondary);">
									{c.caption}
								</p>
							{/if}

							{#if c.status === 'failed' && c.last_error}
								<p class="inline-flex items-center gap-1.5 text-xs font-medium rounded-lg px-2.5 py-1.5 border" style="background-color: var(--danger-soft); color: var(--danger); border-color: var(--danger-border);">
									<AlertTriangle class="h-3.5 w-3.5 shrink-0" />
									<span class="truncate">{c.last_error}</span>
								</p>
							{/if}

							<div class="mt-auto pt-3 border-t flex items-center justify-between gap-2 text-[11px]" style="border-color: var(--border-hairline); color: var(--ink-muted);">
								<div class="flex items-center gap-2 min-w-0">
									{#if c.category}
										<span class="rounded-md px-1.5 py-0.5 text-[10px] font-bold uppercase tracking-[0.06em] shrink-0" style="background-color: var(--accent-soft); color: var(--accent-text);">
											{c.category}
										</span>
									{/if}
									<span class="inline-flex items-center gap-1 truncate tabular-nums">
										<Calendar class="h-3 w-3 shrink-0" />
										{c.scheduled_at ? formatRelativeTime(c.scheduled_at) : 'Unscheduled'}
									</span>
								</div>
								<ArrowRight class="h-3.5 w-3.5 shrink-0 opacity-60 group-hover:translate-x-0.5 group-hover:text-[#2563EB] dark:group-hover:text-[#93C5FD] transition" />
							</div>
						</div>
					</a>
				{/each}
			</div>

			<div class="flex items-center justify-between pt-1 text-xs" style="color: var(--ink-muted);">
				<span>Menampilkan {items.length} dari {total} carousel</span>
			</div>
		{/if}
	</div>
</div>

<CreateCarouselModal
	open={showCreateModal}
	onClose={() => (showCreateModal = false)}
	onCreated={handleCreated}
/>
