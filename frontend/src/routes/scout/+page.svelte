<script lang="ts">
	import { onMount } from 'svelte';
	import { api } from '#lib/api.ts';
	import {
		copyToClipboard,
		formatRelativeTime,
		SCOUT_STATUS_META
	} from '#lib/format.ts';
	import DivisionIcon from '#lib/components/DivisionIcon.svelte';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import type {
		CompanyProfile,
		CompanyScrapeRequest,
		Order,
		ScoutStatsResponse
	} from '#lib/types.ts';
	import {
		AlertTriangle,
		CheckCircle2,
		Copy,
		ExternalLink,
		Globe,
		MapPin,
		Pencil,
		Play,
		Plus,
		RefreshCw,
		Search,
		Trash2,
		X
	} from 'lucide-svelte';

	let stats = $state<ScoutStatsResponse | null>(null);
	let requests = $state<CompanyScrapeRequest[]>([]);
	let orders = $state<Order[]>([]);
	let loading = $state(true);
	let refreshing = $state(false);
	let statusFilter = $state<string>('all');
	let searchQuery = $state('');
	let busyId = $state<string | null>(null);
	let confirmDeleteId = $state<string | null>(null);

	// Create Request Modal
	let showCreateModal = $state(false);
	let creating = $state(false);
	let formOrderId = $state('');
	let formCompanyName = $state('');
	let formCompanyUrl = $state('');
	let formLocationHint = $state('');
	let formPriority = $state<'normal' | 'urgent'>('normal');
	let formNotes = $state('');
	let formRunImmediately = $state(false);
	let formFocusFields = $state<Record<string, boolean>>({
		alamat: true,
		profil: true,
		visi_misi: true,
		kontak: true,
		struktur: false,
		produk: false
	});

	// Manual Result Submit Modal
	let submitTarget = $state<CompanyScrapeRequest | null>(null);
	let submittingResult = $state(false);
	let resOfficialName = $state('');
	let resIndustry = $state('');
	let resAddress = $state('');
	let resCity = $state('');
	let resWebsite = $state('');
	let resPhone = $state('');
	let resEmail = $state('');
	let resFoundedYear = $state('');
	let resOverview = $state('');
	let resVision = $state('');
	let resMissionRaw = $state('');
	let resProductsRaw = $state('');
	let resOrgStructure = $state('');
	let resSourceUrl = $state('');
	let resApplyToOrder = $state(false);

	const focusOptions = [
		{ key: 'alamat', label: 'Alamat' },
		{ key: 'profil', label: 'Profil / Sejarah' },
		{ key: 'visi_misi', label: 'Visi & Misi' },
		{ key: 'kontak', label: 'Kontak Resmi' },
		{ key: 'struktur', label: 'Struktur Organisasi' },
		{ key: 'produk', label: 'Produk & Layanan' }
	];

	function statusMeta(status: string) {
		return SCOUT_STATUS_META[status] ?? SCOUT_STATUS_META.pending;
	}

	async function loadAll(silent = false) {
		if (!silent) loading = true;
		else refreshing = true;
		try {
			const [sRes, listRes] = await Promise.all([
				api.scoutStats(),
				api.listScoutRequests({
					status: statusFilter !== 'all' ? statusFilter : undefined,
					q: searchQuery.trim() || undefined,
					limit: 100
				})
			]);
			stats = sRes;
			requests = listRes.items;
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memuat antrean Divisi Scout');
		} finally {
			loading = false;
			refreshing = false;
		}
	}

	async function ensureOrdersLoaded() {
		if (orders.length > 0) return;
		try {
			const res = await api.listOrders({ limit: 50, sort: 'deadline_asc' });
			orders = res.items;
		} catch {
			// keep modal usable without order dropdown
		}
	}

	async function openCreateModal() {
		formOrderId = '';
		formCompanyName = '';
		formCompanyUrl = '';
		formLocationHint = '';
		formPriority = 'normal';
		formNotes = '';
		formRunImmediately = false;
		showCreateModal = true;
		await ensureOrdersLoaded();
	}

	async function handleCreateRequest(e: SubmitEvent) {
		e.preventDefault();
		if (!formCompanyName.trim()) {
			toast.error('Nama perusahaan / instansi wajib diisi');
			return;
		}
		creating = true;
		try {
			const selectedFocus = focusOptions
				.filter((f) => formFocusFields[f.key])
				.map((f) => f.label);
			const created = await api.createScoutRequest({
				order_id: formOrderId.trim() || null,
				company_name: formCompanyName.trim(),
				company_url: formCompanyUrl.trim() || null,
				location_hint: formLocationHint.trim() || null,
				focus_fields: selectedFocus,
				request_notes: formNotes.trim() || undefined,
				priority: formPriority,
				run_immediately: formRunImmediately
			});
			showCreateModal = false;
			if (created.status === 'completed') {
				toast.success(`Data "${created.company_name}" berhasil di-scrape!`);
			} else if (created.status === 'failed') {
				toast.error(`Request dibuat, namun auto-scrape gagal: ${created.last_error ?? 'cek URL'}`);
			} else {
				toast.success(`Request "${created.company_name}" masuk antrean Divisi Scout!`);
			}
			await loadAll(true);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal membuat request Scout');
		} finally {
			creating = false;
		}
	}

	async function handleRunScrape(req: CompanyScrapeRequest) {
		busyId = req.id;
		try {
			const updated = await api.runScoutRequest(req.id);
			if (updated.status === 'completed') {
				toast.success(`Scrape selesai untuk "${updated.company_name}"!`);
			} else {
				toast.error(`Scrape gagal: ${updated.last_error ?? 'Sumber tidak bisa diakses'}`);
			}
			await loadAll(true);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal menjalankan scrape');
		} finally {
			busyId = null;
		}
	}

	async function handleApplyToOrder(req: CompanyScrapeRequest) {
		if (!req.order_id) return;
		busyId = `apply-${req.id}`;
		try {
			await api.applyScoutToOrder(req.id);
			toast.success(`Data "${req.company_name}" diterapkan ke catatan order ${req.order_code ?? ''}!`);
			await loadAll(true);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal menerapkan data ke order');
		} finally {
			busyId = null;
		}
	}

	async function handleDelete(req: CompanyScrapeRequest) {
		busyId = `del-${req.id}`;
		try {
			await api.deleteScoutRequest(req.id);
			toast.success(`Request "${req.company_name}" dihapus`);
			confirmDeleteId = null;
			await loadAll(true);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal menghapus request');
		} finally {
			busyId = null;
		}
	}

	function openSubmitModal(req: CompanyScrapeRequest) {
		submitTarget = req;
		const p = req.result_profile;
		resOfficialName = p?.official_name ?? req.company_name;
		resIndustry = p?.industry ?? '';
		resAddress = p?.address ?? '';
		resCity = p?.city ?? req.location_hint ?? '';
		resWebsite = p?.website ?? req.company_url ?? '';
		resPhone = p?.phone ?? '';
		resEmail = p?.email ?? '';
		resFoundedYear = p?.founded_year ?? '';
		resOverview = p?.overview ?? '';
		resVision = p?.vision ?? '';
		resMissionRaw = (p?.mission ?? []).join('\n');
		resProductsRaw = (p?.products_services ?? []).join(', ');
		resOrgStructure = p?.org_structure ?? '';
		resSourceUrl = req.sources[0]?.url ?? req.company_url ?? '';
		resApplyToOrder = Boolean(req.order_id);
	}

	async function handleSubmitManualResult(e: SubmitEvent) {
		e.preventDefault();
		if (!submitTarget || !resOfficialName.trim()) {
			toast.error('Nama resmi perusahaan wajib diisi');
			return;
		}
		submittingResult = true;
		try {
			const profile: CompanyProfile = {
				official_name: resOfficialName.trim(),
				industry: resIndustry.trim() || null,
				address: resAddress.trim() || null,
				city: resCity.trim() || null,
				website: resWebsite.trim() || null,
				phone: resPhone.trim() || null,
				email: resEmail.trim() || null,
				founded_year: resFoundedYear.trim() || null,
				overview: resOverview.trim() || null,
				vision: resVision.trim() || null,
				mission: resMissionRaw
					.split('\n')
					.map((s) => s.trim())
					.filter(Boolean),
				products_services: resProductsRaw
					.split(',')
					.map((s) => s.trim())
					.filter(Boolean),
				org_structure: resOrgStructure.trim() || null,
				operating_hours: null,
				additional_facts: []
			};
			const srcList = resSourceUrl.trim()
				? [{ title: resOfficialName.trim(), url: resSourceUrl.trim() }]
				: [];
			await api.submitScoutResult(submitTarget.id, {
				result_profile: profile,
				sources: srcList,
				scrape_method: 'manual_executive',
				apply_to_order: resApplyToOrder && Boolean(submitTarget.order_id)
			});
			toast.success('Hasil data perusahaan tersimpan!');
			submitTarget = null;
			await loadAll(true);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal menyimpan hasil Scout');
		} finally {
			submittingResult = false;
		}
	}

	function formatProfileCopy(req: CompanyScrapeRequest): string {
		const p = req.result_profile;
		if (!p) return req.company_name;
		const lines = [`Profil Perusahaan: ${p.official_name}`];
		if (p.industry) lines.push(`Bidang Usaha: ${p.industry}`);
		if (p.address) lines.push(`Alamat: ${p.address}`);
		if (p.city) lines.push(`Kota: ${p.city}`);
		if (p.website) lines.push(`Website: ${p.website}`);
		if (p.phone) lines.push(`Telepon: ${p.phone}`);
		if (p.email) lines.push(`Email: ${p.email}`);
		if (p.founded_year) lines.push(`Tahun Berdiri: ${p.founded_year}`);
		if (p.overview) lines.push(`Ringkasan: ${p.overview}`);
		if (p.vision) lines.push(`Visi: ${p.vision}`);
		if (p.mission?.length) lines.push(`Misi: ${p.mission.join('; ')}`);
		if (p.products_services?.length) lines.push(`Produk/Layanan: ${p.products_services.join(', ')}`);
		if (p.org_structure) lines.push(`Struktur: ${p.org_structure}`);
		return lines.join('\n');
	}

	async function handleCopyProfile(req: CompanyScrapeRequest) {
		if (await copyToClipboard(formatProfileCopy(req))) {
			toast.success(`Profil "${req.company_name}" disalin`);
		}
	}

	onMount(() => {
		void loadAll();
	});
</script>

<svelte:head>
	<title>Divisi Scout — Company Intel &amp; Scraper — diformat.id</title>
</svelte:head>

<div class="space-y-6">
	<!-- Header -->
	<div class="flex flex-col sm:flex-row sm:items-center justify-between gap-4">
		<div class="flex items-start gap-3">
			<DivisionIcon division="scout" size="lg" badge />
			<div>
				<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: #0284C7;">
					Divisi Scout · Company Intel &amp; Scraper
				</p>
				<h1 class="text-2xl sm:text-3xl font-extrabold tracking-[-0.02em]" style="color: var(--ink-primary);">
					Riset &amp; Scrape Perusahaan
				</h1>
				<p class="text-xs sm:text-sm mt-0.5" style="color: var(--ink-muted);">
					Antrean pencarian profil perusahaan/instansi dari Workers — eksekusi hybrid via Scout Agent API atau built-in server scrape (SSRF-safe).
				</p>
			</div>
		</div>

		<div class="flex flex-wrap items-center gap-2 shrink-0">
			<button type="button" onclick={() => loadAll(true)} class="btn-ghost text-xs py-2 px-3">
				<RefreshCw class="h-3.5 w-3.5 {refreshing ? 'animate-spin' : ''}" />
				Refresh
			</button>
			<button type="button" onclick={openCreateModal} class="btn-cobalt text-xs py-2 px-3.5">
				<Plus class="h-3.5 w-3.5" />
				Request Scrape Perusahaan
			</button>
		</div>
	</div>

	<!-- KPI Cards -->
	<div class="grid grid-cols-2 lg:grid-cols-4 gap-3">
		<div class="paper-card p-4 space-y-1">
			<p class="text-[10.5px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Pending Antrean</p>
			<p class="text-2xl sm:text-3xl font-extrabold tabular-nums" style="color: var(--ink-primary);">
				{stats ? stats.pending : '—'}
			</p>
			<p class="text-[11px]" style="color: var(--ink-muted);">Siap di-claim Scout Agent</p>
		</div>
		<div class="paper-card p-4 space-y-1">
			<p class="text-[10.5px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Sedang Scrape</p>
			<p class="text-2xl sm:text-3xl font-extrabold tabular-nums" style="color: #0284C7;">
				{stats ? stats.in_progress : '—'}
			</p>
			<p class="text-[11px]" style="color: var(--ink-muted);">Lease aktif di agent/server</p>
		</div>
		<div class="paper-card p-4 space-y-1">
			<p class="text-[10.5px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Selesai</p>
			<p class="text-2xl sm:text-3xl font-extrabold tabular-nums" style="color: var(--success);">
				{stats ? stats.completed : '—'}
			</p>
			<p class="text-[11px]" style="color: var(--ink-muted);">Siap dipakai Workers</p>
		</div>
		<div class="paper-card p-4 space-y-1">
			<p class="text-[10.5px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Diterapkan ke Order</p>
			<p class="text-2xl sm:text-3xl font-extrabold tabular-nums" style="color: var(--accent-text);">
				{stats ? stats.applied_count : '—'}
			</p>
			<p class="text-[11px]" style="color: var(--ink-muted);">Masuk Source of Truth</p>
		</div>
	</div>

	<!-- Filters -->
	<div class="paper-card p-3.5 flex flex-col md:flex-row md:items-center justify-between gap-3">
		<div class="flex flex-wrap gap-1.5">
			{#each [
				{ id: 'all', label: 'Semua' },
				{ id: 'pending', label: 'Pending' },
				{ id: 'in_progress', label: 'Proses' },
				{ id: 'completed', label: 'Selesai' },
				{ id: 'failed', label: 'Gagal' }
			] as tab (tab.id)}
				<button
					type="button"
					onclick={() => {
						statusFilter = tab.id;
						void loadAll(true);
					}}
					class="segmented-pill text-xs py-1.5 px-3 {statusFilter === tab.id ? 'segmented-pill-active' : ''}"
				>
					{tab.label}
				</button>
			{/each}
		</div>

		<form
			onsubmit={(e) => {
				e.preventDefault();
				void loadAll(true);
			}}
			class="flex items-center gap-2 w-full md:w-72"
		>
			<div class="relative flex-1">
				<Search class="h-3.5 w-3.5 absolute left-3 top-1/2 -translate-y-1/2 opacity-50" />
				<input
					type="text"
					class="archival-input pl-8 py-1.5 text-xs w-full"
					placeholder="Cari nama PT / kode order..."
					bind:value={searchQuery}
				/>
			</div>
			<button type="submit" class="btn-ghost text-xs py-1.5 px-2.5">Cari</button>
		</form>
	</div>

	<!-- Request List -->
	{#if loading}
		<div class="paper-card p-8 text-center text-sm" style="color: var(--ink-muted);">
			Memuat antrean Divisi Scout...
		</div>
	{:else if requests.length === 0}
		<div class="paper-card p-10 text-center space-y-2">
			<p class="text-sm font-bold" style="color: var(--ink-primary);">Belum ada request scrape perusahaan.</p>
			<p class="text-xs" style="color: var(--ink-muted);">
				Workers dapat mengirim request dari halaman detail order atau klik <strong>+ Request Scrape Perusahaan</strong>.
			</p>
		</div>
	{:else}
		<div class="space-y-4">
			{#each requests as req (req.id)}
				<article class="paper-card p-5 space-y-4">
					<div class="flex flex-col lg:flex-row lg:items-start justify-between gap-3">
						<div class="space-y-1.5 min-w-0">
							<div class="flex flex-wrap items-center gap-1.5">
								<span
									class="rounded-full px-2.5 py-0.5 text-[10px] font-extrabold uppercase tracking-[0.05em] border"
									style="background-color: {statusMeta(req.status).bg}; color: {statusMeta(req.status).text}; border-color: {statusMeta(req.status).border};"
								>
									{statusMeta(req.status).label}
								</span>
								{#if req.priority === 'urgent'}
									<span class="rounded-full px-2 py-0.5 text-[10px] font-extrabold uppercase bg-[#FEF08A] text-[#0F172A]">
										Urgent
									</span>
								{/if}
								{#if req.order_id && req.order_code}
									<a
										href="/orders/{req.order_id}"
										class="font-mono text-[10.5px] font-extrabold px-2 py-0.5 rounded-md bg-[#0F172A] text-[#FEF08A] hover:opacity-90"
									>
										{req.order_code}
									</a>
								{/if}
								{#if req.applied_to_order_at}
									<span class="rounded-full bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 px-2 py-0.5 text-[10px] font-extrabold inline-flex items-center gap-1">
										<CheckCircle2 class="h-3 w-3" />
										Diterapkan ke Order
									</span>
								{/if}
								<span class="text-[11px]" style="color: var(--ink-muted);">
									· {req.requested_by_label} · {formatRelativeTime(req.created_at)}
								</span>
							</div>

							<h2 class="text-lg font-extrabold" style="color: var(--ink-primary);">
								{req.company_name}
							</h2>

							<div class="flex flex-wrap items-center gap-3 text-xs" style="color: var(--ink-secondary);">
								{#if req.company_url}
									<a
										href={req.company_url}
										target="_blank"
										rel="noopener noreferrer"
										class="inline-flex items-center gap-1 hover:underline font-medium"
										style="color: #0284C7;"
									>
										<Globe class="h-3.5 w-3.5" />
										{req.company_url}
									</a>
								{/if}
								{#if req.location_hint}
									<span class="inline-flex items-center gap-1">
										<MapPin class="h-3.5 w-3.5 opacity-70" />
										{req.location_hint}
									</span>
								{/if}
							</div>

							{#if req.focus_fields.length > 0}
								<div class="flex flex-wrap gap-1 pt-0.5">
									{#each req.focus_fields as ff, idx (`${req.id}-ff-${idx}`)}
										<span class="rounded px-2 py-0.5 text-[10px] font-semibold" style="background-color: var(--bg-subtle); color: var(--ink-secondary);">
											{ff}
										</span>
									{/each}
								</div>
							{/if}

							{#if req.request_notes}
								<p class="text-xs italic" style="color: var(--ink-muted);">"{req.request_notes}"</p>
							{/if}
						</div>

						<!-- Actions -->
						<div class="flex flex-wrap items-center gap-2 shrink-0">
							{#if req.status === 'pending' || req.status === 'failed'}
								<button
									type="button"
									disabled={busyId !== null}
									onclick={() => handleRunScrape(req)}
									class="btn-cobalt text-xs py-1.5 px-3"
								>
									<Play class="h-3.5 w-3.5" />
									{busyId === req.id ? 'Scraping...' : 'Jalankan Scrape'}
								</button>
							{/if}
							<button
								type="button"
								disabled={busyId !== null}
								onclick={() => openSubmitModal(req)}
								class="btn-ghost text-xs py-1.5 px-3"
							>
								<Pencil class="h-3.5 w-3.5" />
								{req.result_profile ? 'Edit Hasil' : 'Input Hasil'}
							</button>
							{#if req.status === 'completed' && req.order_id}
								<button
									type="button"
									disabled={busyId !== null}
									onclick={() => handleApplyToOrder(req)}
									class="btn-cobalt text-xs py-1.5 px-3"
								>
									<CheckCircle2 class="h-3.5 w-3.5" />
									{busyId === `apply-${req.id}`
										? 'Menerapkan...'
										: req.applied_to_order_at
											? 'Terapkan Ulang'
											: 'Terapkan ke Order'}
								</button>
							{/if}
							{#if req.result_profile}
								<button
									type="button"
									onclick={() => handleCopyProfile(req)}
									class="btn-ghost text-xs py-1.5 px-2.5"
									title="Salin profil"
								>
									<Copy class="h-3.5 w-3.5" />
								</button>
							{/if}
							{#if confirmDeleteId === req.id}
								<button type="button" onclick={() => (confirmDeleteId = null)} class="btn-ghost text-xs py-1.5 px-2.5">
									Batal
								</button>
								<button
									type="button"
									disabled={busyId !== null}
									onclick={() => handleDelete(req)}
									class="btn-danger text-xs py-1.5 px-2.5"
								>
									Hapus
								</button>
							{:else}
								<button
									type="button"
									onclick={() => (confirmDeleteId = req.id)}
									class="btn-ghost text-xs py-1.5 px-2"
									style="color: var(--danger); border-color: var(--danger-border);"
									aria-label="Hapus request"
								>
									<Trash2 class="h-3.5 w-3.5" />
								</button>
							{/if}
						</div>
					</div>

					{#if req.status === 'in_progress' && req.locked_by}
						<div class="rounded-lg border px-3 py-2 text-xs" style="border-color: rgba(2, 132, 199, 0.35); background-color: rgba(2, 132, 199, 0.08); color: #0284C7;">
							Sedang dikerjakan oleh <strong>{req.locked_by}</strong>
							{#if req.locked_until}
								· lease hingga {formatRelativeTime(req.locked_until)}
							{/if}
						</div>
					{/if}

					{#if req.status === 'failed' && req.last_error}
						<div class="rounded-lg border px-3 py-2 text-xs flex items-start gap-2" style="background-color: var(--danger-soft); border-color: var(--danger-border); color: var(--danger);">
							<AlertTriangle class="h-4 w-4 shrink-0 mt-0.5" />
							<span>{req.last_error}</span>
						</div>
					{/if}

					{#if req.result_profile}
						<div class="rounded-xl border p-4 space-y-3 text-xs" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
							<div class="flex flex-wrap items-center justify-between gap-2">
								<p class="font-extrabold text-sm" style="color: var(--ink-primary);">
									{req.result_profile.official_name}
								</p>
								<div class="flex flex-wrap items-center gap-1.5 text-[10px] font-bold">
									{#if req.scrape_method}
										<span class="rounded px-2 py-0.5 font-mono" style="background-color: var(--bg-subtle); color: var(--ink-secondary);">
											{req.scrape_method}
										</span>
									{/if}
									{#if req.llm_used}
										<span class="rounded px-2 py-0.5 bg-[#FEF08A] text-[#0F172A]">LLM Synthesized</span>
									{/if}
								</div>
							</div>

							<div class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-2.5">
								{#if req.result_profile.industry}
									<div>
										<p class="text-[10px] font-bold uppercase" style="color: var(--ink-muted);">Bidang Usaha</p>
										<p style="color: var(--ink-primary);">{req.result_profile.industry}</p>
									</div>
								{/if}
								{#if req.result_profile.address}
									<div>
										<p class="text-[10px] font-bold uppercase" style="color: var(--ink-muted);">Alamat</p>
										<p style="color: var(--ink-primary);">{req.result_profile.address}</p>
									</div>
								{/if}
								{#if req.result_profile.city}
									<div>
										<p class="text-[10px] font-bold uppercase" style="color: var(--ink-muted);">Kota / Wilayah</p>
										<p style="color: var(--ink-primary);">{req.result_profile.city}</p>
									</div>
								{/if}
								{#if req.result_profile.phone}
									<div>
										<p class="text-[10px] font-bold uppercase" style="color: var(--ink-muted);">Telepon</p>
										<p class="font-mono" style="color: var(--ink-primary);">{req.result_profile.phone}</p>
									</div>
								{/if}
								{#if req.result_profile.email}
									<div>
										<p class="text-[10px] font-bold uppercase" style="color: var(--ink-muted);">Email</p>
										<p class="font-mono" style="color: var(--ink-primary);">{req.result_profile.email}</p>
									</div>
								{/if}
								{#if req.result_profile.founded_year}
									<div>
										<p class="text-[10px] font-bold uppercase" style="color: var(--ink-muted);">Tahun Berdiri</p>
										<p style="color: var(--ink-primary);">{req.result_profile.founded_year}</p>
									</div>
								{/if}
							</div>

							{#if req.result_profile.overview}
								<div>
									<p class="text-[10px] font-bold uppercase" style="color: var(--ink-muted);">Ringkasan Profil</p>
									<p class="leading-relaxed" style="color: var(--ink-secondary);">{req.result_profile.overview}</p>
								</div>
							{/if}

							{#if req.result_profile.vision}
								<div>
									<p class="text-[10px] font-bold uppercase" style="color: var(--ink-muted);">Visi</p>
									<p style="color: var(--ink-secondary);">{req.result_profile.vision}</p>
								</div>
							{/if}

							{#if req.result_profile.mission?.length}
								<div>
									<p class="text-[10px] font-bold uppercase" style="color: var(--ink-muted);">Misi</p>
									<ul class="list-disc list-inside space-y-0.5" style="color: var(--ink-secondary);">
										{#each req.result_profile.mission as m, idx (`${req.id}-m-${idx}`)}
											<li>{m}</li>
										{/each}
									</ul>
								</div>
							{/if}

							{#if req.result_profile.products_services?.length}
								<div>
									<p class="text-[10px] font-bold uppercase mb-1" style="color: var(--ink-muted);">Produk &amp; Layanan</p>
									<div class="flex flex-wrap gap-1">
										{#each req.result_profile.products_services as ps, idx (`${req.id}-ps-${idx}`)}
											<span class="rounded px-2 py-0.5 text-[10.5px] font-semibold" style="background-color: var(--bg-subtle); color: var(--ink-primary);">
												{ps}
											</span>
										{/each}
									</div>
								</div>
							{/if}

							{#if req.result_profile.org_structure}
								<div>
									<p class="text-[10px] font-bold uppercase" style="color: var(--ink-muted);">Struktur Organisasi</p>
									<p style="color: var(--ink-secondary);">{req.result_profile.org_structure}</p>
								</div>
							{/if}

							{#if req.sources.length > 0}
								<div class="pt-2 border-t space-y-1" style="border-color: var(--border-hairline);">
									<p class="text-[10px] font-bold uppercase" style="color: var(--ink-muted);">
										Sumber ({req.sources.length})
									</p>
									<div class="flex flex-wrap gap-2">
										{#each req.sources as src, idx (`${req.id}-src-${idx}`)}
											<a
												href={src.url}
												target="_blank"
												rel="noopener noreferrer"
												class="inline-flex items-center gap-1 rounded-md border px-2 py-0.5 text-[10.5px] font-medium hover:border-[#0284C7]"
												style="border-color: var(--border-hairline); color: #0284C7;"
											>
												<span class="truncate max-w-[200px]">{src.title}</span>
												<ExternalLink class="h-2.5 w-2.5 shrink-0" />
											</a>
										{/each}
									</div>
								</div>
							{/if}
						</div>
					{/if}
				</article>
			{/each}
		</div>
	{/if}
</div>

<!-- Create Scout Request Modal -->
{#if showCreateModal}
	<div class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-[#0F172A]/60 backdrop-blur-xs">
		<div class="paper-card w-full max-w-lg max-h-[90vh] overflow-y-auto p-5 sm:p-6 space-y-4" role="dialog" aria-modal="true">
			<div class="flex items-center justify-between">
				<h2 class="text-lg font-extrabold" style="color: var(--ink-primary);">Request Scrape Perusahaan</h2>
				<button type="button" onclick={() => (showCreateModal = false)} class="btn-ghost p-1.5" aria-label="Tutup">
					<X class="h-4 w-4" />
				</button>
			</div>
			<form onsubmit={handleCreateRequest} class="space-y-3.5 text-xs">
				<div>
					<label for="scout-order" class="block font-bold uppercase tracking-[0.06em] mb-1" style="color: var(--ink-secondary);">
						Hubungkan ke Order (Opsional)
					</label>
					<select id="scout-order" class="archival-input w-full" bind:value={formOrderId}>
						<option value="">— Tanpa order (riset umum) —</option>
						{#each orders as ord (ord.id)}
							<option value={ord.id}>{ord.order_code} · {ord.client_name} ({ord.report_type.toUpperCase()})</option>
						{/each}
					</select>
				</div>

				<div>
					<label for="scout-company" class="block font-bold uppercase tracking-[0.06em] mb-1" style="color: var(--ink-secondary);">
						Nama Perusahaan / Instansi *
					</label>
					<input
						id="scout-company"
						type="text"
						required
						class="archival-input w-full"
						placeholder="Contoh: PT Telkom Indonesia Tbk"
						bind:value={formCompanyName}
					/>
				</div>

				<div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
					<div>
						<label for="scout-url" class="block font-bold uppercase tracking-[0.06em] mb-1" style="color: var(--ink-secondary);">
							URL Website (Opsional)
						</label>
						<input
							id="scout-url"
							type="text"
							class="archival-input w-full"
							placeholder="https://perusahaan.co.id"
							bind:value={formCompanyUrl}
						/>
					</div>
					<div>
						<label for="scout-loc" class="block font-bold uppercase tracking-[0.06em] mb-1" style="color: var(--ink-secondary);">
							Kota / Lokasi (Opsional)
						</label>
						<input
							id="scout-loc"
							type="text"
							class="archival-input w-full"
							placeholder="Contoh: Bandung"
							bind:value={formLocationHint}
						/>
					</div>
				</div>

				<div>
					<p class="font-bold uppercase tracking-[0.06em] mb-1.5" style="color: var(--ink-secondary);">
						Fokus Data yang Dicari
					</p>
					<div class="flex flex-wrap gap-2">
						{#each focusOptions as opt (opt.key)}
							<label class="inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 cursor-pointer" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<input type="checkbox" class="accent-[#0284C7]" bind:checked={formFocusFields[opt.key]} />
								<span>{opt.label}</span>
							</label>
						{/each}
					</div>
				</div>

				<div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
					<div>
						<label for="scout-prio" class="block font-bold uppercase tracking-[0.06em] mb-1" style="color: var(--ink-secondary);">
							Prioritas
						</label>
						<select id="scout-prio" class="archival-input w-full" bind:value={formPriority}>
							<option value="normal">Normal</option>
							<option value="urgent">Urgent</option>
						</select>
					</div>
				</div>

				<div>
					<label for="scout-notes" class="block font-bold uppercase tracking-[0.06em] mb-1" style="color: var(--ink-secondary);">
						Catatan untuk Scout
					</label>
					<textarea
						id="scout-notes"
						rows="2"
						class="archival-input w-full"
						placeholder="Misal: fokus cabang Bandung untuk BAB II laporan PKL"
						bind:value={formNotes}
					></textarea>
				</div>

				<label class="flex items-center gap-2 rounded-lg border px-3 py-2 cursor-pointer" style="border-color: rgba(2, 132, 199, 0.35); background-color: rgba(2, 132, 199, 0.08);">
					<input type="checkbox" class="accent-[#0284C7]" bind:checked={formRunImmediately} />
					<span class="font-semibold" style="color: var(--ink-primary);">
						Langsung jalankan built-in scrape dari server sekarang
					</span>
				</label>

				<div class="flex justify-end gap-2 pt-2">
					<button type="button" onclick={() => (showCreateModal = false)} class="btn-ghost py-2 px-3">
						Batal
					</button>
					<button type="submit" disabled={creating} class="btn-cobalt py-2 px-4">
						<Plus class="h-3.5 w-3.5" />
						{creating ? 'Memproses...' : formRunImmediately ? 'Buat & Scrape Sekarang' : 'Kirim ke Antrean'}
					</button>
				</div>
			</form>
		</div>
	</div>
{/if}

<!-- Manual Result Submit Modal -->
{#if submitTarget}
	<div class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-[#0F172A]/60 backdrop-blur-xs">
		<div class="paper-card w-full max-w-xl max-h-[90vh] overflow-y-auto p-5 sm:p-6 space-y-4" role="dialog" aria-modal="true">
			<div class="flex items-center justify-between">
				<h2 class="text-lg font-extrabold" style="color: var(--ink-primary);">Input / Edit Hasil Scout</h2>
				<button type="button" onclick={() => (submitTarget = null)} class="btn-ghost p-1.5" aria-label="Tutup">
					<X class="h-4 w-4" />
				</button>
			</div>
			<form onsubmit={handleSubmitManualResult} class="space-y-3 text-xs">
				<div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
					<div>
						<label for="res-name" class="block font-bold uppercase mb-1" style="color: var(--ink-secondary);">Nama Resmi *</label>
						<input id="res-name" type="text" required class="archival-input w-full" bind:value={resOfficialName} />
					</div>
					<div>
						<label for="res-ind" class="block font-bold uppercase mb-1" style="color: var(--ink-secondary);">Bidang Usaha</label>
						<input id="res-ind" type="text" class="archival-input w-full" bind:value={resIndustry} />
					</div>
					<div>
						<label for="res-addr" class="block font-bold uppercase mb-1" style="color: var(--ink-secondary);">Alamat Lengkap</label>
						<input id="res-addr" type="text" class="archival-input w-full" bind:value={resAddress} />
					</div>
					<div>
						<label for="res-city" class="block font-bold uppercase mb-1" style="color: var(--ink-secondary);">Kota</label>
						<input id="res-city" type="text" class="archival-input w-full" bind:value={resCity} />
					</div>
					<div>
						<label for="res-web" class="block font-bold uppercase mb-1" style="color: var(--ink-secondary);">Website</label>
						<input id="res-web" type="text" class="archival-input w-full" bind:value={resWebsite} />
					</div>
					<div>
						<label for="res-year" class="block font-bold uppercase mb-1" style="color: var(--ink-secondary);">Tahun Berdiri</label>
						<input id="res-year" type="text" class="archival-input w-full" bind:value={resFoundedYear} />
					</div>
					<div>
						<label for="res-phone" class="block font-bold uppercase mb-1" style="color: var(--ink-secondary);">Telepon</label>
						<input id="res-phone" type="text" class="archival-input w-full" bind:value={resPhone} />
					</div>
					<div>
						<label for="res-email" class="block font-bold uppercase mb-1" style="color: var(--ink-secondary);">Email</label>
						<input id="res-email" type="text" class="archival-input w-full" bind:value={resEmail} />
					</div>
				</div>
				<div>
					<label for="res-ov" class="block font-bold uppercase mb-1" style="color: var(--ink-secondary);">Ringkasan Profil</label>
					<textarea id="res-ov" rows="3" class="archival-input w-full" bind:value={resOverview}></textarea>
				</div>
				<div>
					<label for="res-vis" class="block font-bold uppercase mb-1" style="color: var(--ink-secondary);">Visi</label>
					<input id="res-vis" type="text" class="archival-input w-full" bind:value={resVision} />
				</div>
				<div>
					<label for="res-mis" class="block font-bold uppercase mb-1" style="color: var(--ink-secondary);">Misi (1 poin per baris)</label>
					<textarea id="res-mis" rows="2" class="archival-input w-full" bind:value={resMissionRaw}></textarea>
				</div>
				<div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
					<div>
						<label for="res-prod" class="block font-bold uppercase mb-1" style="color: var(--ink-secondary);">Produk / Layanan (pisah koma)</label>
						<input id="res-prod" type="text" class="archival-input w-full" bind:value={resProductsRaw} />
					</div>
					<div>
						<label for="res-src" class="block font-bold uppercase mb-1" style="color: var(--ink-secondary);">URL Sumber Utama</label>
						<input id="res-src" type="text" class="archival-input w-full" placeholder="https://..." bind:value={resSourceUrl} />
					</div>
				</div>
				<div>
					<label for="res-org" class="block font-bold uppercase mb-1" style="color: var(--ink-secondary);">Struktur Organisasi</label>
					<input id="res-org" type="text" class="archival-input w-full" bind:value={resOrgStructure} />
				</div>

				{#if submitTarget.order_id}
					<label class="flex items-center gap-2 rounded-lg border px-3 py-2 cursor-pointer" style="border-color: var(--accent-soft-border); background-color: var(--accent-soft);">
						<input type="checkbox" class="accent-[#2563EB]" bind:checked={resApplyToOrder} />
						<span class="font-semibold" style="color: var(--ink-primary);">
							Langsung terapkan ke catatan order {submitTarget.order_code ?? ''}
						</span>
					</label>
				{/if}

				<div class="flex justify-end gap-2 pt-2">
					<button type="button" onclick={() => (submitTarget = null)} class="btn-ghost py-2 px-3">Batal</button>
					<button type="submit" disabled={submittingResult} class="btn-cobalt py-2 px-4">
						{submittingResult ? 'Menyimpan...' : 'Simpan Hasil'}
					</button>
				</div>
			</form>
		</div>
	</div>
{/if}
