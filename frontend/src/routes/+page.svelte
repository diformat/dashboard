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
	<title>Queue — diformat.id Carousel Dashboard</title>
</svelte:head>

<div class="space-y-6">
	<!-- Page Heading -->
	<div class="flex flex-col sm:flex-row sm:items-end justify-between gap-4">
		<div>
			<h1 class="text-2xl sm:text-3xl font-extrabold tracking-[-0.025em]" style="color: var(--ink-primary);">
				Antrean Carousel
			</h1>
			<p class="mt-1 text-sm" style="color: var(--ink-muted);">
				Review draft dari agent, atur slide & jadwal, lalu set ke Ready untuk dipublikasikan ke Instagram.
			</p>
		</div>
		<div class="flex items-center gap-2 shrink-0">
			<button type="button" onclick={loadData} class="btn-ghost" title="Refresh data">
				<RefreshCw class="h-4 w-4 {loading ? 'animate-spin' : ''}" />
				<span class="hidden sm:inline">Refresh</span>
			</button>
			<button type="button" onclick={() => (showCreateModal = true)} class="btn-amber">
				<Plus class="h-4 w-4" />
				New Carousel
			</button>
		</div>
	</div>

	<!-- Compact Editorial Metrics Bar -->
	{#if stats}
		<div
			class="paper-card grid grid-cols-2 lg:grid-cols-4 divide-y lg:divide-y-0 lg:divide-x overflow-hidden"
			style="border-color: var(--border-hairline);"
		>
			<div class="p-4 sm:px-5" style="border-color: var(--border-hairline);">
				<p class="text-[11px] font-bold uppercase tracking-wider" style="color: var(--ink-muted);">
					Total Carousel
				</p>
				<div class="mt-1 flex items-baseline gap-2">
					<span class="text-2xl font-extrabold tabular-nums" style="color: var(--ink-primary);">
						{stats.total_carousels}
					</span>
					<span class="text-xs font-mono" style="color: var(--ink-muted);">
						{stats.total_slides} slide • {formatBytes(stats.total_storage_bytes)}
					</span>
				</div>
			</div>
			<div class="p-4 sm:px-5" style="border-color: var(--border-hairline);">
				<p class="text-[11px] font-bold uppercase tracking-wider" style="color: var(--ink-muted);">
					Ready Queue
				</p>
				<div class="mt-1 flex items-baseline gap-2">
					<span class="text-2xl font-extrabold tabular-nums text-emerald-600 dark:text-emerald-400">
						{stats.by_status.ready}
					</span>
					{#if stats.ready_due_count > 0}
						<span class="text-xs font-semibold" style="color: var(--accent-text);">
							{stats.ready_due_count} siap tayang
						</span>
					{/if}
				</div>
			</div>
			<div class="p-4 sm:px-5" style="border-color: var(--border-hairline);">
				<p class="text-[11px] font-bold uppercase tracking-wider" style="color: var(--ink-muted);">
					Published
				</p>
				<div class="mt-1 flex items-baseline gap-2">
					<span class="text-2xl font-extrabold tabular-nums" style="color: var(--ink-primary);">
						{stats.by_status.published}
					</span>
					<span class="text-xs" style="color: var(--ink-muted);">selesai</span>
				</div>
			</div>
			<div class="p-4 sm:px-5" style="border-color: var(--border-hairline);">
				<p class="text-[11px] font-bold uppercase tracking-wider" style="color: var(--ink-muted);">
					Perlu Perhatian
				</p>
				<div class="mt-1 flex items-baseline gap-2">
					<span class="text-2xl font-extrabold tabular-nums {stats.by_status.failed + stats.stuck_publishing_count > 0 ? 'text-red-600 dark:text-red-400' : ''}" style={stats.by_status.failed + stats.stuck_publishing_count > 0 ? '' : 'color: var(--ink-primary);'}>
						{stats.by_status.failed + stats.stuck_publishing_count}
					</span>
					<span class="text-xs" style="color: var(--ink-muted);">
						{stats.by_status.failed} failed • {stats.stuck_publishing_count} stuck
					</span>
				</div>
			</div>
		</div>
	{/if}

	<!-- Archival Folder Tabs + Filters -->
	<div>
		<div class="flex items-end gap-1 overflow-x-auto no-scrollbar px-1" role="tablist">
			{#each TABS as tab (tab.key)}
				<button
					type="button"
					role="tab"
					aria-selected={activeTab === tab.key}
					onclick={() => selectTab(tab.key)}
					class="folder-tab {activeTab === tab.key ? 'folder-tab-active' : ''}"
				>
					<span>{tab.label}</span>
					<span
						class="rounded-full px-1.5 py-0.5 text-[10px] font-bold tabular-nums leading-none"
						style={activeTab === tab.key
							? 'background-color: var(--accent-soft); color: var(--accent-text);'
							: 'background-color: var(--bg-subtle); color: var(--ink-muted);'}
					>
						{tabCount(tab.key)}
					</span>
				</button>
			{/each}
		</div>

		<div class="paper-card rounded-tl-none p-4 sm:p-5 space-y-5">
			<!-- Filter Bar -->
			<div class="flex flex-col md:flex-row gap-2.5">
				<div class="relative flex-1">
					<Search class="h-4 w-4 absolute left-3 top-1/2 -translate-y-1/2 opacity-50" />
					<input
						type="search"
						class="archival-input pl-9 py-2 text-sm"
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
							class="archival-input pl-8 py-2 text-sm pr-8"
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
						Belum ada carousel di tab ini
					</p>
					<p class="mt-1 text-sm max-w-md mx-auto" style="color: var(--ink-muted);">
						Buat carousel baru lewat dashboard atau kirim lewat API <code class="font-mono text-xs px-1 py-0.5 rounded" style="background-color: var(--bg-subtle);">POST /api/v1/carousels</code> dari agent kamu.
					</p>
					<button type="button" onclick={() => (showCreateModal = true)} class="btn-amber mt-4">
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
								<span class="absolute bottom-2.5 right-2.5 rounded-full bg-gray-900/75 px-2 py-0.5 text-[11px] font-semibold text-white tabular-nums backdrop-blur-xs">
									{c.slides.length} slide
								</span>
							</div>

							<!-- Body -->
							<div class="p-4 flex-1 flex flex-col gap-2">
								<div class="flex items-start justify-between gap-2">
									<h3 class="text-[15px] font-bold leading-snug line-clamp-2" style="color: var(--ink-primary);">
										{c.title}
									</h3>
								</div>

								{#if c.caption}
									<p class="text-xs leading-relaxed line-clamp-2" style="color: var(--ink-secondary);">
										{c.caption}
									</p>
								{/if}

								{#if c.status === 'failed' && c.last_error}
									<p class="inline-flex items-center gap-1.5 text-xs font-medium rounded-lg px-2 py-1" style="background-color: var(--danger-soft); color: var(--danger);">
										<AlertTriangle class="h-3.5 w-3.5 shrink-0" />
										<span class="truncate">{c.last_error}</span>
									</p>
								{/if}

								<div class="mt-auto pt-3 border-t flex items-center justify-between gap-2 text-[11px]" style="border-color: var(--border-hairline); color: var(--ink-muted);">
									<div class="flex items-center gap-2 min-w-0">
										{#if c.category}
											<span class="rounded px-1.5 py-0.5 font-semibold shrink-0" style="background-color: var(--bg-subtle); color: var(--ink-secondary);">
												{c.category}
											</span>
										{/if}
										<span class="inline-flex items-center gap-1 truncate tabular-nums">
											<Calendar class="h-3 w-3 shrink-0" />
											{c.scheduled_at ? formatRelativeTime(c.scheduled_at) : 'Unscheduled'}
										</span>
									</div>
									<ArrowRight class="h-3.5 w-3.5 shrink-0 opacity-60 group-hover:translate-x-0.5 group-hover:text-amber-500 transition" />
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
</div>

<CreateCarouselModal
	open={showCreateModal}
	onClose={() => (showCreateModal = false)}
	onCreated={handleCreated}
/>
