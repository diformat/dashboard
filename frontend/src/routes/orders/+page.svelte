<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { api } from '#lib/api.ts';
	import {
		copyToClipboard,
		formatIdr,
		formatRelativeTime,
		formatShortDate,
		fromLocalDatetimeInputValue,
		isOrderInQaStage,
		isOrderRawProductionStage,
		ORDER_FILE_LIMITS,
		ORDER_STATUS_META
	} from '#lib/format.ts';
	import { inbox } from '#lib/stores/inbox.svelte.ts';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import type {
		Order,
		OrderPricingConfigResponse,
		OrderStatsResponse,
		OrderStatus,
		PackageType,
		ReportType
	} from '#lib/types.ts';
	import {
		BookOpen,
		CalendarClock,
		FileCheck,
		FileScan,
		FileText,
		Image as ImageIcon,
		Plus,
		RotateCcw,
		Save,
		Search,
		SlidersHorizontal,
		Sparkles,
		X,
		ArrowRight,
		CheckCircle2,
		Link2
	} from 'lucide-svelte';

	let orders = $state<Order[]>([]);
	let stats = $state<OrderStatsResponse | null>(null);
	let pricingConfig = $state<OrderPricingConfigResponse | null>(null);
	let loading = $state(true);

	let pipelineScope = $state<'workers' | 'all'>('workers');
	let statusFilter = $state<string>('all');
	let reportFilter = $state<string>('all');
	let searchQuery = $state('');

	let showCreateModal = $state(false);
	let creating = $state(false);
	let newClientName = $state('');
	let newClientWa = $state('');
	let newMajor = $state('');
	let newInstitutionName = $state('');
	let newReportType = $state<ReportType>('pkl');
	let newPackageType = $state<PackageType>('paket_lengkap');
	let newDeadlineLocal = $state(defaultDeadline());
	let newRawNotes = $state('');
	let newGuidelineText = $state('');
	let newRawDocxFiles = $state<File[]>([]);
	let newGuidelineFiles = $state<File[]>([]);
	let newScannedDocs = $state<File[]>([]);
	let newPhotos = $state<File[]>([]);

	// Global Pricing Config Modal
	let showPricingModal = $state(false);
	let savingPricing = $state(false);
	let editPaketRapiBase = $state(45000);
	let editPaketLengkapBase = $state(120000);
	let editBasePages = $state(20);
	let editExtraPageStep = $state(10);
	let editExtraPageFee = $state(15000);
	let editBaseChapters = $state(5);
	let editExtraChapterFee = $state(10000);
	let editExpressHours = $state(24);
	let editExpressPct = $state(50);
	let editPriorityHours = $state(72);
	let editPriorityPct = $state(25);
	let editRoundingUnit = $state(1000);

	let loadSeq = 0;
	let searchTimer: ReturnType<typeof setTimeout> | null = null;

	const workerStatusKeys: OrderStatus[] = ['intake_pending', 'quoted', 'outline_approval', 'drafting'];
	const qaStatusKeys: OrderStatus[] = ['qa_review', 'ready_to_send', 'completed_acc'];

	function simulateQuote(
		pkg: PackageType,
		pages: number,
		chapters: number,
		urgency: 'reguler' | 'prioritas' | 'express'
	): number {
		const base = pkg === 'paket_rapi' ? Number(editPaketRapiBase) || 0 : Number(editPaketLengkapBase) || 0;
		const incPages = Math.max(1, Number(editBasePages) || 20);
		const step = Math.max(1, Number(editExtraPageStep) || 10);
		const extraPageFee = Math.max(0, Number(editExtraPageFee) || 0);
		const incChapters = Math.max(1, Number(editBaseChapters) || 5);
		const extraChFee = Math.max(0, Number(editExtraChapterFee) || 0);
		const extraPageTiers = Math.floor((Math.max(0, pages - incPages) + (step - 1)) / step);
		const extraChapters = Math.max(0, chapters - incChapters);
		const subtotal = base + extraPageTiers * extraPageFee + extraChapters * extraChFee;
		const mult =
			urgency === 'express'
				? Math.max(0, Number(editExpressPct) || 0) / 100
				: urgency === 'prioritas'
					? Math.max(0, Number(editPriorityPct) || 0) / 100
					: 0;
		const unit = Math.max(1, Number(editRoundingUnit) || 1000);
		const urgencyFee = Math.round((subtotal * mult) / unit) * unit;
		return subtotal + urgencyFee;
	}

	const simRapiReguler = $derived(simulateQuote('paket_rapi', 20, 5, 'reguler'));
	const simLengkapPrioritas = $derived(simulateQuote('paket_lengkap', 30, 6, 'prioritas'));
	const simLengkapExpress = $derived(simulateQuote('paket_lengkap', 30, 6, 'express'));

	function populatePricingForm(cfg: OrderPricingConfigResponse | null) {
		editPaketRapiBase = cfg?.paket_rapi_base_idr ?? 45000;
		editPaketLengkapBase = cfg?.paket_lengkap_base_idr ?? 120000;
		editBasePages = cfg?.base_pages_included ?? 20;
		editExtraPageStep = cfg?.extra_page_step ?? 10;
		editExtraPageFee = cfg?.extra_page_fee_idr ?? 15000;
		editBaseChapters = cfg?.base_chapters_included ?? 5;
		editExtraChapterFee = cfg?.extra_chapter_fee_idr ?? 10000;
		editExpressHours = cfg?.express_max_hours ?? 24;
		editExpressPct = Math.round((cfg?.express_multiplier ?? 0.5) * 100);
		editPriorityHours = cfg?.priority_max_hours ?? 72;
		editPriorityPct = Math.round((cfg?.priority_multiplier ?? 0.25) * 100);
		editRoundingUnit = cfg?.rounding_unit_idr ?? 1000;
	}

	async function openPricingModal() {
		try {
			pricingConfig = await api.getOrderPricingConfig();
		} catch {
			// keep cached config or defaults
		}
		populatePricingForm(pricingConfig);
		showPricingModal = true;
	}

	async function handleSavePricing(e: SubmitEvent) {
		e.preventDefault();
		if (savingPricing) return;
		savingPricing = true;
		try {
			const updated = await api.updateOrderPricingConfig({
				paket_rapi_base_idr: Math.round(Number(editPaketRapiBase) || 0),
				paket_lengkap_base_idr: Math.round(Number(editPaketLengkapBase) || 0),
				base_pages_included: Math.round(Number(editBasePages) || 20),
				extra_page_step: Math.round(Number(editExtraPageStep) || 10),
				extra_page_fee_idr: Math.round(Number(editExtraPageFee) || 0),
				base_chapters_included: Math.round(Number(editBaseChapters) || 5),
				extra_chapter_fee_idr: Math.round(Number(editExtraChapterFee) || 0),
				express_max_hours: Math.round(Number(editExpressHours) || 24),
				express_multiplier: Math.max(0, Number(editExpressPct) || 0) / 100,
				priority_max_hours: Math.round(Number(editPriorityHours) || 72),
				priority_multiplier: Math.max(0, Number(editPriorityPct) || 0) / 100,
				rounding_unit_idr: Math.round(Number(editRoundingUnit) || 1000)
			});
			pricingConfig = updated;
			populatePricingForm(updated);
			showPricingModal = false;
			toast.success('Tarif global berhasil disimpan! Form /order & Agent 1 langsung pakai harga baru.');
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal menyimpan pengaturan tarif');
		} finally {
			savingPricing = false;
		}
	}

	async function handleResetPricing() {
		if (savingPricing) return;
		savingPricing = true;
		try {
			const reset = await api.updateOrderPricingConfig({ reset_to_default: true });
			pricingConfig = reset;
			populatePricingForm(reset);
			toast.success('Tarif dikembalikan ke default awal.');
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal mereset tarif');
		} finally {
			savingPricing = false;
		}
	}

	const qaTotalCount = $derived.by(() => {
		if (!stats) return orders.filter(isOrderInQaStage).length;
		return (
			stats.by_status.qa_review +
			stats.by_status.ready_to_send +
			stats.by_status.completed_acc
		);
	});

	const visibleOrders = $derived.by(() => {
		if (pipelineScope === 'all' || statusFilter !== 'all') return orders;
		return orders.filter(isOrderRawProductionStage);
	});

	function defaultDeadline(): string {
		const dt = new Date(Date.now() + 4 * 24 * 60 * 60 * 1000);
		const pad = (n: number) => String(n).padStart(2, '0');
		return `${dt.getFullYear()}-${pad(dt.getMonth() + 1)}-${pad(dt.getDate())}T17:00`;
	}

	function openCreateModal() {
		newDeadlineLocal = defaultDeadline();
		showCreateModal = true;
	}

	function scheduleSearchReload() {
		if (searchTimer) clearTimeout(searchTimer);
		searchTimer = setTimeout(() => {
			searchTimer = null;
			void loadData();
		}, 250);
	}

	function appendLimitedFiles(
		current: File[],
		incomingList: FileList | null,
		limit: number,
		label: string
	): File[] {
		const incoming = incomingList ? Array.from(incomingList) : [];
		if (incoming.length === 0) return current;
		const seen = new Set(current.map((f) => `${f.name}:${f.size}:${f.lastModified}`));
		const next = [...current];
		let dropped = 0;
		for (const file of incoming) {
			const key = `${file.name}:${file.size}:${file.lastModified}`;
			if (seen.has(key)) continue;
			if (next.length >= limit) {
				dropped += 1;
				continue;
			}
			seen.add(key);
			next.push(file);
		}
		if (dropped > 0) {
			toast.error(`Maksimal ${limit} file ${label} per order (${dropped} file tidak ditambahkan).`);
		}
		return next;
	}

	function handleAdminRawDocxChange(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		newRawDocxFiles = appendLimitedFiles(
			newRawDocxFiles,
			input.files,
			ORDER_FILE_LIMITS.raw_docx,
			'Dokumen Mentah'
		);
		input.value = '';
	}

	function handleAdminGuidelineChange(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		newGuidelineFiles = appendLimitedFiles(
			newGuidelineFiles,
			input.files,
			ORDER_FILE_LIMITS.guideline,
			'Buku Panduan'
		);
		input.value = '';
	}

	function handleAdminScannedDocsChange(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		newScannedDocs = appendLimitedFiles(
			newScannedDocs,
			input.files,
			ORDER_FILE_LIMITS.scanned_doc,
			'Scan Dokumen'
		);
		input.value = '';
	}

	function handleAdminPhotosChange(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		newPhotos = appendLimitedFiles(
			newPhotos,
			input.files,
			ORDER_FILE_LIMITS.photo,
			'Foto Dokumentasi'
		);
		input.value = '';
	}

	function removeAdminRawDocxAt(idx: number) {
		newRawDocxFiles = newRawDocxFiles.filter((_, i) => i !== idx);
	}

	function removeAdminGuidelineAt(idx: number) {
		newGuidelineFiles = newGuidelineFiles.filter((_, i) => i !== idx);
	}

	function removeAdminScannedDocAt(idx: number) {
		newScannedDocs = newScannedDocs.filter((_, i) => i !== idx);
	}

	function removeAdminPhotoAt(idx: number) {
		newPhotos = newPhotos.filter((_, i) => i !== idx);
	}

	async function loadData() {
		const seq = ++loadSeq;
		loading = true;
		try {
			const [listRes, statsRes, cfgRes] = await Promise.all([
				api.listOrders({
					status: statusFilter !== 'all' ? statusFilter : undefined,
					report_type: reportFilter !== 'all' ? reportFilter : undefined,
					q: searchQuery.trim() || undefined,
					sort: 'created_desc'
				}),
				api.ordersStats(),
				api.getOrderPricingConfig().catch(() => null)
			]);
			if (seq !== loadSeq) return;
			orders = listRes.items;
			stats = statsRes;
			if (cfgRes) pricingConfig = cfgRes;
		} catch (err) {
			if (seq !== loadSeq) return;
			toast.error(err instanceof Error ? err.message : 'Gagal memuat daftar order');
		} finally {
			if (seq === loadSeq) {
				loading = false;
			}
		}
	}

	async function handleCopyIntakeLink() {
		const url = `${window.location.origin}/order`;
		if (await copyToClipboard(url)) {
			toast.success(`Link publik disalin: ${url}`);
		}
	}

	async function handleAdminCreate(e: SubmitEvent) {
		e.preventDefault();
		if (!newClientName.trim() || !newClientWa.trim()) {
			toast.error('Nama klien dan WA wajib diisi');
			return;
		}
		const deadlineIso = fromLocalDatetimeInputValue(newDeadlineLocal);
		if (!deadlineIso) {
			toast.error('Masukkan tanggal & jam deadline yang valid');
			return;
		}
		creating = true;
		try {
			const fd = new FormData();
			fd.set('client_name', newClientName.trim());
			fd.set('client_wa', newClientWa.trim());
			fd.set('major', newMajor.trim());
			fd.set('institution_name', newInstitutionName.trim());
			fd.set('report_type', newReportType);
			fd.set('package_type', newPackageType);
			fd.set('deadline_at', deadlineIso);
			fd.set('raw_notes', newRawNotes.trim());
			fd.set('guideline_text', newGuidelineText.trim());
			for (const df of newRawDocxFiles) fd.append('raw_docx', df);
			for (const gf of newGuidelineFiles) fd.append('guideline', gf);
			for (const sf of newScannedDocs) fd.append('scanned_doc', sf);
			for (const p of newPhotos) fd.append('photos', p);

			const created = await api.createOrder(fd);
			toast.success(`Order ${created.order_code} dibuat & Agent 1 sudah kirim quote ke Inbox!`);
			showCreateModal = false;
			newClientName = '';
			newClientWa = '';
			newMajor = '';
			newInstitutionName = '';
			newDeadlineLocal = defaultDeadline();
			newRawNotes = '';
			newGuidelineText = '';
			newRawDocxFiles = [];
			newGuidelineFiles = [];
			newScannedDocs = [];
			newPhotos = [];
			await Promise.all([loadData(), inbox.refresh()]);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal membuat order');
		} finally {
			creating = false;
		}
	}

	function statusBadgeStyle(status: string): string {
		switch (status) {
			case 'completed_acc':
				return 'background-color: var(--success-soft); color: var(--success); border: 1px solid var(--success-border);';
			case 'ready_to_send':
				return 'background-color: var(--accent); color: #ffffff; border: 1px solid var(--accent);';
			case 'outline_approval':
			case 'qa_review':
				return 'background-color: #FEF08A; color: #0F172A; border: 1px solid #FDE047;';
			default:
				return 'background-color: var(--accent-soft); color: var(--accent-text); border: 1px solid var(--accent-soft-border);';
		}
	}

	onMount(() => {
		loadData();
	});

	onDestroy(() => {
		if (searchTimer) {
			clearTimeout(searchTimer);
			searchTimer = null;
		}
	});
</script>

<svelte:head>
	<title>Workers — diformat.id Executive Dashboard</title>
</svelte:head>

<div class="space-y-6">
	<!-- Header -->
	<div class="flex flex-col md:flex-row md:items-end justify-between gap-4">
		<div class="space-y-2">
			<span class="pill-label pill-cobalt">
				<FileText class="h-3.5 w-3.5" />
				Divisi Workers · Data Mentah &amp; Produksi Laporan
			</span>
			<h1 class="text-3xl sm:text-4xl font-extrabold tracking-[-0.03em] leading-[1.1]" style="color: var(--ink-primary);">
				Antrean produksi <span class="stabilo-mark">tim Workers.</span>
			</h1>
			<p class="text-sm max-w-2xl" style="color: var(--ink-muted);">
				Fokus pada order yang masih berupa data mentah, quote panduan, outline, dan penyusunan `.docx`. Begitu dokumen jadi, audit berpindah ke <strong>Divisi QA</strong>.
			</p>
		</div>
		<div class="flex flex-wrap items-center gap-2 shrink-0">
			<button type="button" onclick={handleCopyIntakeLink} class="btn-ghost">
				<Link2 class="h-4 w-4 text-[#2563EB] dark:text-[#93C5FD]" />
				Copy Link /order
			</button>
			<a href="/order" target="_blank" rel="noopener noreferrer" class="btn-ghost">
				Buka Form Publik
			</a>
			<button type="button" onclick={openPricingModal} class="btn-ghost">
				<SlidersHorizontal class="h-4 w-4 text-[#2563EB] dark:text-[#93C5FD]" />
				Atur Tarif
			</button>
			<button type="button" onclick={openCreateModal} class="btn-cobalt">
				<Plus class="h-4 w-4" />
				Input Order
			</button>
		</div>
	</div>

	<!-- Division Scope Switcher -->
	<div class="paper-card p-3 flex flex-wrap items-center justify-between gap-2.5">
		<div class="flex flex-wrap items-center gap-1.5">
			<button
				type="button"
				onclick={() => {
					pipelineScope = 'workers';
					statusFilter = 'all';
					loadData();
				}}
				class="segmented-pill {pipelineScope === 'workers' && statusFilter === 'all' ? 'segmented-pill-active' : ''}"
			>
				Antrean Workers · Data &amp; Produksi
			</button>
			<button
				type="button"
				onclick={() => {
					pipelineScope = 'all';
					statusFilter = 'all';
					loadData();
				}}
				class="segmented-pill {pipelineScope === 'all' && statusFilter === 'all' ? 'segmented-pill-active' : ''}"
			>
				Semua Pipeline ({stats?.total_orders ?? orders.length})
			</button>
		</div>

		<a
			href="/qa"
			class="inline-flex items-center gap-1.5 rounded-xl border px-3 py-1.5 text-xs font-extrabold transition-colors hover:opacity-90 shrink-0"
			style="background-color: rgba(13, 148, 136, 0.13); color: #0D9488; border-color: rgba(13, 148, 136, 0.30);"
		>
			<FileCheck class="h-3.5 w-3.5" />
			Divisi QA · Dokumen Jadi ({qaTotalCount})
			<ArrowRight class="h-3.5 w-3.5" />
		</a>
	</div>

	<!-- Dark Ink 7-Stage Pipeline Strip grouped by Workers vs QA -->
	<div class="rounded-2xl border border-[#334155] bg-[#0F172A] p-4 sm:p-5 text-white shadow-lg space-y-3.5">
		<div class="flex flex-wrap items-center justify-between gap-2">
			<div class="flex items-center gap-2">
				<Sparkles class="h-4 w-4 text-[#FEF08A]" />
				<span class="text-[11px] font-bold uppercase tracking-[0.08em] text-[#93C5FD]">
					1 Pipeline Terpadu: Workers (Data &amp; Produksi) → QA (Dokumen Jadi)
				</span>
			</div>
			{#if stats}
				<div class="flex flex-wrap items-center gap-3 text-xs text-slate-300 tabular-nums">
					<span>Total: <strong class="text-white">{stats.total_orders}</strong></span>
					<span>Due Soon: <strong class="text-[#FEF08A]">{stats.due_soon_count}</strong></span>
					<span>Revenue ACC: <strong class="text-emerald-300">{formatIdr(stats.completed_revenue_idr)}</strong></span>
				</div>
			{/if}
		</div>

		<div class="grid grid-cols-1 xl:grid-cols-12 gap-2.5">
			<div class="xl:col-span-7 space-y-1.5">
				<p class="text-[9.5px] font-extrabold uppercase tracking-[0.08em] text-[#93C5FD]">
					Workers · Data &amp; Produksi
				</p>
				<div class="grid grid-cols-2 sm:grid-cols-5 gap-2">
					<button
						type="button"
						onclick={() => {
							statusFilter = 'all';
							pipelineScope = 'all';
							loadData();
						}}
						class="rounded-xl border px-3 py-2 text-left transition-all cursor-pointer {statusFilter === 'all' && pipelineScope === 'all'
							? 'bg-[#2563EB] border-[#60A5FA] text-white'
							: 'bg-[#1E293B] border-[#334155] text-slate-200 hover:border-[#93C5FD]'}"
					>
						<p class="text-[10px] font-bold uppercase tracking-[0.06em] opacity-80">Semua</p>
						<p class="text-lg font-extrabold tabular-nums mt-0.5">{stats?.total_orders ?? 0}</p>
					</button>

					{#each workerStatusKeys as key (key)}
						<button
							type="button"
							onclick={() => {
								statusFilter = key;
								pipelineScope = 'workers';
								loadData();
							}}
							class="rounded-xl border px-3 py-2 text-left transition-all cursor-pointer {statusFilter === key
								? 'bg-[#2563EB] border-[#60A5FA] text-white'
								: 'bg-[#1E293B] border-[#334155] text-slate-200 hover:border-[#93C5FD]'}"
						>
							<p class="text-[10px] font-bold uppercase tracking-[0.06em] opacity-80 truncate">
								{ORDER_STATUS_META[key].shortLabel}
							</p>
							<p class="text-lg font-extrabold tabular-nums mt-0.5">
								{stats?.by_status[key] ?? 0}
							</p>
						</button>
					{/each}
				</div>
			</div>

			<div class="xl:col-span-5 space-y-1.5">
				<p class="text-[9.5px] font-extrabold uppercase tracking-[0.08em] text-[#5EEAD4]">
					QA · Dokumen Jadi
				</p>
				<div class="grid grid-cols-3 gap-2">
					{#each qaStatusKeys as key (key)}
						<button
							type="button"
							onclick={() => {
								statusFilter = key;
								pipelineScope = 'all';
								loadData();
							}}
							class="rounded-xl border px-3 py-2 text-left transition-all cursor-pointer {statusFilter === key
								? 'bg-[#0D9488] border-[#5EEAD4] text-white'
								: 'bg-[#132A2E] border-[#1E4B4F] text-teal-100 hover:border-[#5EEAD4]'}"
						>
							<p class="text-[10px] font-bold uppercase tracking-[0.06em] opacity-85 truncate">
								{ORDER_STATUS_META[key].shortLabel}
							</p>
							<p class="text-lg font-extrabold tabular-nums mt-0.5">
								{stats?.by_status[key] ?? 0}
							</p>
						</button>
					{/each}
				</div>
			</div>
		</div>
	</div>

	<!-- Filters -->
	<div class="paper-card p-3.5 flex flex-col sm:flex-row gap-2.5">
		<div class="relative flex-1">
			<Search class="h-4 w-4 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" style="color: var(--ink-muted);" />
			<input
				type="search"
				class="archival-input pl-9"
				placeholder="Cari kode order, nama klien, jurusan, atau instansi..."
				bind:value={searchQuery}
				oninput={scheduleSearchReload}
			/>
		</div>
		<select class="archival-input sm:w-44" bind:value={reportFilter} onchange={() => loadData()}>
			<option value="all">Semua Jenis</option>
			<option value="pkl">PKL</option>
			<option value="kkn">KKN</option>
			<option value="lpj">LPJ</option>
			<option value="lainnya">Lainnya</option>
		</select>
	</div>

	<!-- Order Cards -->
	{#if loading}
		<div class="paper-card p-8 text-center text-sm" style="color: var(--ink-muted);">
			Memuat antrean order...
		</div>
	{:else if visibleOrders.length === 0}
		<div class="paper-card p-10 text-center space-y-3">
			<FileText class="h-8 w-8 mx-auto" style="color: var(--ink-muted);" />
			<h2 class="font-extrabold text-base" style="color: var(--ink-primary);">
				{pipelineScope === 'workers' && statusFilter === 'all'
					? 'Semua data mentah sudah masuk tahap dokumen jadi!'
					: 'Belum ada order di filter ini'}
			</h2>
			<p class="text-sm max-w-md mx-auto" style="color: var(--ink-muted);">
				{#if pipelineScope === 'workers' && statusFilter === 'all'}
					Cek dokumen `.docx` yang sudah siap diaudit di halaman <a href="/qa" class="font-bold underline" style="color: #0D9488;">Divisi QA</a> atau klik <strong>Semua Pipeline</strong>.
				{:else}
					Bagikan link publik <span class="font-mono font-bold">/order</span> ke klien atau klik <strong>Input Order</strong> untuk memasukkan bahan secara cepat.
				{/if}
			</p>
		</div>
	{:else}
		<div class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
			{#each visibleOrders as o (o.id)}
				<a
					href="/orders/{o.id}"
					class="paper-card paper-card-interactive p-5 flex flex-col justify-between gap-4 no-underline"
				>
					<div class="space-y-3">
						<div class="flex flex-wrap items-start justify-between gap-2">
							<span class="font-mono text-xs font-extrabold px-2 py-0.5 rounded-md" style="background-color: var(--bg-subtle); color: var(--ink-primary);">
								{o.order_code}
							</span>
							<div class="flex flex-wrap items-center gap-1.5">
								{#if isOrderInQaStage(o)}
									<span class="pill-label text-[9.5px]" style="background-color: rgba(13, 148, 136, 0.13); color: #0D9488; border: 1px solid rgba(13, 148, 136, 0.30);">
										Dokumen .docx Jadi · QA
									</span>
								{:else}
									<span class="pill-label text-[9.5px]" style="background-color: rgba(37, 99, 235, 0.10); color: #2563EB; border: 1px solid rgba(37, 99, 235, 0.25);">
										Data &amp; Produksi · Workers
									</span>
								{/if}
								<span class="pill-label text-[10px]" style={statusBadgeStyle(o.status)}>
									{ORDER_STATUS_META[o.status]?.shortLabel ?? o.status}
								</span>
							</div>
						</div>

						<div>
							<h3 class="font-extrabold text-base leading-snug" style="color: var(--ink-primary);">
								{o.client_name}
							</h3>
							<p class="text-xs mt-0.5 font-medium uppercase" style="color: var(--ink-muted);">
								{o.report_type} · {o.package_type === 'paket_lengkap' ? 'Paket Lengkap' : 'Paket Rapi'}
							</p>
							{#if o.major || o.institution_name}
								<p class="text-[11px] mt-0.5 truncate" style="color: var(--ink-secondary);">
									{[o.major, o.institution_name].filter(Boolean).join(' · ')}
								</p>
							{/if}
						</div>

						{#if o.generated_docx_filename}
							<div class="rounded-lg border px-2.5 py-1.5 text-[11px] font-bold truncate" style="border-color: rgba(13, 148, 136, 0.30); background-color: rgba(13, 148, 136, 0.08); color: #0F766E;">
								{o.generated_docx_filename}
							</div>
						{:else if o.extracted_guideline}
							<div class="rounded-lg border px-2.5 py-1.5 text-[11px] font-mono" style="border-color: var(--border-hairline); background-color: var(--bg-elevated); color: var(--ink-secondary);">
								{o.extracted_guideline.paper_size} · Margin {o.extracted_guideline.margin_cm.top}-{o.extracted_guideline.margin_cm.left}-{o.extracted_guideline.margin_cm.bottom}-{o.extracted_guideline.margin_cm.right} cm
							</div>
						{/if}
					</div>

					<div class="pt-3 border-t flex items-center justify-between gap-2 text-xs" style="border-color: var(--border-hairline);">
						<div class="space-y-0.5">
							<p class="font-extrabold tabular-nums" style="color: var(--accent-text);">
								{o.quote_estimate ? formatIdr(o.quote_estimate.total_price_idr) : 'Belum di-quote'}
							</p>
							<p class="flex items-center gap-1" style="color: var(--ink-muted);" title={formatShortDate(o.deadline_at)}>
								<CalendarClock class="h-3 w-3" />
								{formatRelativeTime(o.deadline_at)}
							</p>
						</div>
						<div class="flex items-center gap-1.5">
							{#if o.flywheel_idea_id}
								<span title="Sudah dikirim ke Research & Ide" style="color: var(--success);">
									<CheckCircle2 class="h-4 w-4" />
								</span>
							{/if}
							<span class="inline-flex items-center gap-1 font-bold" style="color: var(--ink-primary);">
								Buka
								<ArrowRight class="h-3.5 w-3.5" />
							</span>
						</div>
					</div>
				</a>
			{/each}
		</div>
	{/if}
</div>

<!-- Admin Create Order Modal -->
{#if showCreateModal}
	<div class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-[#0F172A]/60 backdrop-blur-xs">
		<div class="paper-card w-full max-w-2xl max-h-[90vh] overflow-y-auto p-6 space-y-4" role="dialog" aria-modal="true" aria-labelledby="new-order-title">
			<div class="flex items-center justify-between">
				<h2 id="new-order-title" class="text-lg font-extrabold" style="color: var(--ink-primary);">
					Input Order Cepat (Admin)
				</h2>
				<button type="button" onclick={() => (showCreateModal = false)} class="btn-ghost p-1.5" aria-label="Tutup">
					<X class="h-4 w-4" />
				</button>
			</div>

			<form onsubmit={handleAdminCreate} class="space-y-4">
				<div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
					<div>
						<label for="adm-name" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
							Nama Klien *
						</label>
						<input id="adm-name" type="text" class="archival-input" bind:value={newClientName} required />
					</div>
					<div>
						<label for="adm-wa" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
							Nomor WA *
						</label>
						<input id="adm-wa" type="tel" class="archival-input" placeholder="0812..." bind:value={newClientWa} required />
					</div>
				</div>

				<div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
					<div>
						<label for="adm-major" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
							Jurusan / Program Studi
						</label>
						<input id="adm-major" type="text" class="archival-input" placeholder="Mis. Teknik Informatika / Akuntansi" bind:value={newMajor} />
					</div>
					<div>
						<label for="adm-inst" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
							Nama Instansi / Kampus / Sekolah
						</label>
						<input id="adm-inst" type="text" class="archival-input" placeholder="Mis. Universitas / SMK / PT..." bind:value={newInstitutionName} />
					</div>
				</div>

				<div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
					<div>
						<label for="adm-type" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
							Jenis
						</label>
						<select id="adm-type" class="archival-input" bind:value={newReportType}>
							<option value="pkl">PKL</option>
							<option value="kkn">KKN</option>
							<option value="lpj">LPJ</option>
							<option value="lainnya">Lainnya</option>
						</select>
					</div>
					<div>
						<label for="adm-pkg" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
							Paket
						</label>
						<select id="adm-pkg" class="archival-input" bind:value={newPackageType}>
							<option value="paket_rapi">Paket Rapi ({formatIdr(pricingConfig?.paket_rapi_base_idr ?? 45000)}+)</option>
							<option value="paket_lengkap">Paket Lengkap ({formatIdr(pricingConfig?.paket_lengkap_base_idr ?? 120000)}+)</option>
						</select>
					</div>
					<div>
						<label for="adm-dl" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
							Deadline
						</label>
						<input id="adm-dl" type="datetime-local" class="archival-input" bind:value={newDeadlineLocal} required />
					</div>
				</div>

				<div>
					<label for="adm-notes" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
						Catatan Mentah / Logbook
					</label>
					<textarea id="adm-notes" rows="4" class="archival-input" bind:value={newRawNotes}></textarea>
				</div>

				<div>
					<label for="adm-guide" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
						Teks Panduan Kampus/Sekolah
					</label>
					<textarea id="adm-guide" rows="3" class="archival-input" placeholder="Margin 4-4-3-3, A4, Times New Roman 12pt spasi 1.5..." bind:value={newGuidelineText}></textarea>
				</div>

				<div class="space-y-2.5 text-xs">
					<!-- Domain 1: Dokumen Mentah -->
					<div class="rounded-xl border p-3 space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
						<div class="flex flex-wrap items-center justify-between gap-2">
							<div class="flex items-center gap-2 font-bold" style="color: var(--ink-primary);">
								<span class="h-6 w-6 rounded-lg inline-flex items-center justify-center bg-[#2563EB]/12 text-[#2563EB]">
									<FileText class="h-3.5 w-3.5" />
								</span>
								<span>Dokumen Mentah ({newRawDocxFiles.length}/{ORDER_FILE_LIMITS.raw_docx})</span>
								<span class="text-[10px] font-semibold px-1.5 py-0.5 rounded" style="background-color: var(--bg-subtle); color: var(--ink-muted);">.docx / .txt / .md</span>
							</div>
							<label class="btn-ghost text-[11px] py-1 px-2.5 {newRawDocxFiles.length >= ORDER_FILE_LIMITS.raw_docx ? 'opacity-50 pointer-events-none' : 'cursor-pointer'}">
								{newRawDocxFiles.length >= ORDER_FILE_LIMITS.raw_docx ? 'Penuh' : 'Tambah File'}
								<input type="file" accept=".docx,.txt,.md" multiple disabled={newRawDocxFiles.length >= ORDER_FILE_LIMITS.raw_docx} class="hidden" onchange={handleAdminRawDocxChange} />
							</label>
						</div>
						{#if newRawDocxFiles.length > 0}
							<div class="flex flex-wrap gap-1.5">
								{#each newRawDocxFiles as df, idx (`${df.name}-${df.size}-${df.lastModified}`)}
									<span class="inline-flex items-center gap-1.5 rounded-lg border px-2 py-1 text-[11px] font-semibold max-w-full" style="border-color: var(--border-hairline); background-color: var(--bg-surface); color: var(--ink-primary);">
										<span class="truncate max-w-[160px]">{df.name}</span>
										<button type="button" onclick={() => removeAdminRawDocxAt(idx)} class="hover:opacity-75 cursor-pointer shrink-0" style="color: var(--ink-muted);" aria-label="Hapus {df.name}">
											<X class="h-3 w-3" />
										</button>
									</span>
								{/each}
							</div>
						{/if}
					</div>

					<!-- Domain 2: Buku Panduan Format -->
					<div class="rounded-xl border p-3 space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
						<div class="flex flex-wrap items-center justify-between gap-2">
							<div class="flex items-center gap-2 font-bold" style="color: var(--ink-primary);">
								<span class="h-6 w-6 rounded-lg inline-flex items-center justify-center bg-amber-500/15 text-amber-700 dark:text-amber-300">
									<BookOpen class="h-3.5 w-3.5" />
								</span>
								<span>Buku Panduan Format ({newGuidelineFiles.length}/{ORDER_FILE_LIMITS.guideline})</span>
								<span class="text-[10px] font-semibold px-1.5 py-0.5 rounded" style="background-color: var(--bg-subtle); color: var(--ink-muted);">.pdf / .docx / .txt / gambar</span>
							</div>
							<label class="btn-ghost text-[11px] py-1 px-2.5 {newGuidelineFiles.length >= ORDER_FILE_LIMITS.guideline ? 'opacity-50 pointer-events-none' : 'cursor-pointer'}">
								{newGuidelineFiles.length >= ORDER_FILE_LIMITS.guideline ? 'Penuh' : 'Tambah Panduan'}
								<input type="file" accept=".pdf,.docx,.txt,.md,image/png,image/jpeg,image/webp,.png,.jpg,.jpeg,.webp,.jfif" multiple disabled={newGuidelineFiles.length >= ORDER_FILE_LIMITS.guideline} class="hidden" onchange={handleAdminGuidelineChange} />
							</label>
						</div>
						{#if newGuidelineFiles.length > 0}
							<div class="flex flex-wrap gap-1.5">
								{#each newGuidelineFiles as gf, idx (`${gf.name}-${gf.size}-${gf.lastModified}`)}
									<span class="inline-flex items-center gap-1.5 rounded-lg border px-2 py-1 text-[11px] font-semibold max-w-full" style="border-color: var(--border-hairline); background-color: var(--bg-surface); color: var(--ink-primary);">
										<span class="truncate max-w-[160px]">{gf.name}</span>
										<button type="button" onclick={() => removeAdminGuidelineAt(idx)} class="hover:opacity-75 cursor-pointer shrink-0" style="color: var(--ink-muted);" aria-label="Hapus {gf.name}">
											<X class="h-3 w-3" />
										</button>
									</span>
								{/each}
							</div>
						{/if}
					</div>

					<!-- Domain 3: Scan Dokumen -->
					<div class="rounded-xl border p-3 space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
						<div class="flex flex-wrap items-center justify-between gap-2">
							<div class="flex items-center gap-2 font-bold" style="color: var(--ink-primary);">
								<span class="h-6 w-6 rounded-lg inline-flex items-center justify-center bg-violet-500/15 text-violet-700 dark:text-violet-300">
									<FileScan class="h-3.5 w-3.5" />
								</span>
								<span>Scan Dokumen ({newScannedDocs.length}/{ORDER_FILE_LIMITS.scanned_doc})</span>
								<span class="text-[10px] font-semibold px-1.5 py-0.5 rounded" style="background-color: var(--bg-subtle); color: var(--ink-muted);">.pdf / gambar hasil scan</span>
							</div>
							<label class="btn-ghost text-[11px] py-1 px-2.5 {newScannedDocs.length >= ORDER_FILE_LIMITS.scanned_doc ? 'opacity-50 pointer-events-none' : 'cursor-pointer'}">
								{newScannedDocs.length >= ORDER_FILE_LIMITS.scanned_doc ? 'Penuh' : 'Tambah Scan'}
								<input type="file" accept=".pdf,application/pdf,image/png,image/jpeg,image/webp,image/gif,image/bmp,image/avif,.png,.jpg,.jpeg,.webp,.jfif,.gif,.bmp,.avif" multiple disabled={newScannedDocs.length >= ORDER_FILE_LIMITS.scanned_doc} class="hidden" onchange={handleAdminScannedDocsChange} />
							</label>
						</div>
						{#if newScannedDocs.length > 0}
							<div class="flex flex-wrap gap-1.5">
								{#each newScannedDocs as sf, idx (`${sf.name}-${sf.size}-${sf.lastModified}`)}
									<span class="inline-flex items-center gap-1.5 rounded-lg border px-2 py-1 text-[11px] font-semibold max-w-full" style="border-color: var(--border-hairline); background-color: var(--bg-surface); color: var(--ink-primary);">
										<span class="truncate max-w-[160px]">{sf.name}</span>
										<button type="button" onclick={() => removeAdminScannedDocAt(idx)} class="hover:opacity-75 cursor-pointer shrink-0" style="color: var(--ink-muted);" aria-label="Hapus {sf.name}">
											<X class="h-3 w-3" />
										</button>
									</span>
								{/each}
							</div>
						{/if}
					</div>

					<!-- Domain 4: Foto Dokumentasi -->
					<div class="rounded-xl border p-3 space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
						<div class="flex flex-wrap items-center justify-between gap-2">
							<div class="flex items-center gap-2 font-bold" style="color: var(--ink-primary);">
								<span class="h-6 w-6 rounded-lg inline-flex items-center justify-center bg-emerald-500/15 text-emerald-700 dark:text-emerald-300">
									<ImageIcon class="h-3.5 w-3.5" />
								</span>
								<span>Foto Dokumentasi ({newPhotos.length}/{ORDER_FILE_LIMITS.photo})</span>
								<span class="text-[10px] font-semibold px-1.5 py-0.5 rounded" style="background-color: var(--bg-subtle); color: var(--ink-muted);">.png / .jpg / .webp / .jfif / .gif</span>
							</div>
							<label class="btn-ghost text-[11px] py-1 px-2.5 {newPhotos.length >= ORDER_FILE_LIMITS.photo ? 'opacity-50 pointer-events-none' : 'cursor-pointer'}">
								{newPhotos.length >= ORDER_FILE_LIMITS.photo ? 'Penuh' : 'Tambah Foto'}
								<input type="file" accept="image/png,image/jpeg,image/webp,image/gif,image/bmp,image/avif,.png,.jpg,.jpeg,.webp,.jfif,.gif,.bmp,.avif" multiple disabled={newPhotos.length >= ORDER_FILE_LIMITS.photo} class="hidden" onchange={handleAdminPhotosChange} />
							</label>
						</div>
						{#if newPhotos.length > 0}
							<div class="flex flex-wrap gap-1.5">
								{#each newPhotos as pf, idx (`${pf.name}-${pf.size}-${pf.lastModified}`)}
									<span class="inline-flex items-center gap-1.5 rounded-lg border px-2 py-1 text-[11px] font-semibold max-w-full" style="border-color: var(--border-hairline); background-color: var(--bg-surface); color: var(--ink-primary);">
										<span class="truncate max-w-[160px]">{pf.name}</span>
										<button type="button" onclick={() => removeAdminPhotoAt(idx)} class="hover:opacity-75 cursor-pointer shrink-0" style="color: var(--ink-muted);" aria-label="Hapus {pf.name}">
											<X class="h-3 w-3" />
										</button>
									</span>
								{/each}
							</div>
						{/if}
					</div>
				</div>

				<div class="flex justify-end gap-2 pt-2">
					<button type="button" onclick={() => (showCreateModal = false)} class="btn-ghost">
						Batal
					</button>
					<button type="submit" class="btn-cobalt" disabled={creating}>
						{creating ? 'Menugaskan Workers...' : 'Simpan & Tugaskan Workers'}
					</button>
				</div>
			</form>
		</div>
	</div>
{/if}

<!-- Global Order Pricing Config Modal -->
{#if showPricingModal}
	<div class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-[#0F172A]/60 backdrop-blur-xs">
		<div class="paper-card w-full max-w-2xl max-h-[90vh] overflow-y-auto p-6 space-y-5" role="dialog" aria-modal="true" aria-labelledby="pricing-modal-title">
			<div class="flex items-start justify-between gap-3">
				<div>
					<div class="flex flex-wrap items-center gap-2">
						<h2 id="pricing-modal-title" class="text-lg font-extrabold" style="color: var(--ink-primary);">
							Pengaturan Tarif &amp; Rumus Harga
						</h2>
						{#if pricingConfig?.is_custom}
							<span class="pill-label pill-cobalt text-[10px]">Custom Aktif</span>
						{:else}
							<span class="pill-label text-[10px]" style="background-color: var(--bg-subtle); color: var(--ink-muted);">Default</span>
						{/if}
					</div>
					<p class="text-xs mt-1" style="color: var(--ink-muted);">
						Perubahan langsung berlaku untuk form publik <span class="font-mono">/order</span> dan kalkulasi otomatis Agent 1 pada order baru.
					</p>
				</div>
				<button type="button" onclick={() => (showPricingModal = false)} class="btn-ghost p-1.5" aria-label="Tutup">
					<X class="h-4 w-4" />
				</button>
			</div>

			<form onsubmit={handleSavePricing} class="space-y-5">
				<!-- Harga Dasar -->
				<div class="space-y-2.5">
					<h3 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
						1. Harga Dasar per Paket (IDR)
					</h3>
					<div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
						<label class="block space-y-1">
							<span class="text-xs font-bold" style="color: var(--ink-secondary);">Paket Rapi (format saja)</span>
							<input type="number" min="0" step="1000" class="archival-input w-full font-mono text-sm" bind:value={editPaketRapiBase} required />
						</label>
						<label class="block space-y-1">
							<span class="text-xs font-bold" style="color: var(--ink-secondary);">Paket Lengkap (susun + format)</span>
							<input type="number" min="0" step="1000" class="archival-input w-full font-mono text-sm" bind:value={editPaketLengkapBase} required />
						</label>
					</div>
				</div>

				<!-- Kompleksitas Halaman & BAB -->
				<div class="space-y-2.5">
					<h3 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
						2. Biaya Kompleksitas Halaman &amp; BAB
					</h3>
					<div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
						<label class="block space-y-1">
							<span class="text-xs font-bold" style="color: var(--ink-secondary);">Batas hal. dasar</span>
							<input type="number" min="1" max="500" class="archival-input w-full font-mono text-sm" bind:value={editBasePages} required />
						</label>
						<label class="block space-y-1">
							<span class="text-xs font-bold" style="color: var(--ink-secondary);">Kelipatan hal. ekstra</span>
							<input type="number" min="1" max="200" class="archival-input w-full font-mono text-sm" bind:value={editExtraPageStep} required />
						</label>
						<label class="block space-y-1">
							<span class="text-xs font-bold" style="color: var(--ink-secondary);">Biaya / kelipatan (IDR)</span>
							<input type="number" min="0" step="1000" class="archival-input w-full font-mono text-sm" bind:value={editExtraPageFee} required />
						</label>
					</div>
					<div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
						<label class="block space-y-1">
							<span class="text-xs font-bold" style="color: var(--ink-secondary);">Batas jumlah BAB dasar</span>
							<input type="number" min="1" max="30" class="archival-input w-full font-mono text-sm" bind:value={editBaseChapters} required />
						</label>
						<label class="block space-y-1">
							<span class="text-xs font-bold" style="color: var(--ink-secondary);">Biaya per BAB ekstra (IDR)</span>
							<input type="number" min="0" step="1000" class="archival-input w-full font-mono text-sm" bind:value={editExtraChapterFee} required />
						</label>
					</div>
				</div>

				<!-- Biaya Urgensi -->
				<div class="space-y-2.5">
					<h3 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
						3. Biaya Urgensi Deadline &amp; Pembulatan
					</h3>
					<div class="grid grid-cols-2 sm:grid-cols-5 gap-3">
						<label class="block space-y-1">
							<span class="text-[11px] font-bold" style="color: var(--ink-secondary);">Express ≤ (jam)</span>
							<input type="number" min="1" max="720" class="archival-input w-full font-mono text-xs" bind:value={editExpressHours} required />
						</label>
						<label class="block space-y-1">
							<span class="text-[11px] font-bold" style="color: var(--ink-secondary);">Express (+%)</span>
							<input type="number" min="0" max="500" step="1" class="archival-input w-full font-mono text-xs" bind:value={editExpressPct} required />
						</label>
						<label class="block space-y-1">
							<span class="text-[11px] font-bold" style="color: var(--ink-secondary);">Prioritas ≤ (jam)</span>
							<input type="number" min="1" max="2160" class="archival-input w-full font-mono text-xs" bind:value={editPriorityHours} required />
						</label>
						<label class="block space-y-1">
							<span class="text-[11px] font-bold" style="color: var(--ink-secondary);">Prioritas (+%)</span>
							<input type="number" min="0" max="500" step="1" class="archival-input w-full font-mono text-xs" bind:value={editPriorityPct} required />
						</label>
						<label class="block space-y-1 col-span-2 sm:col-span-1">
							<span class="text-[11px] font-bold" style="color: var(--ink-secondary);">Pembulatan (Rp)</span>
							<input type="number" min="1" max="100000" step="500" class="archival-input w-full font-mono text-xs" bind:value={editRoundingUnit} required />
						</label>
					</div>
				</div>

				<!-- Live Simulator -->
				<div class="rounded-xl border border-[#334155] bg-[#0F172A] text-white p-4 space-y-2.5">
					<p class="text-[10.5px] font-bold uppercase tracking-[0.08em] text-[#93C5FD]">
						Simulasi Harga Real-Time
					</p>
					<div class="grid grid-cols-1 sm:grid-cols-3 gap-2.5 text-xs">
						<div class="rounded-lg bg-[#1E293B] border border-[#334155] p-3">
							<p class="text-slate-300 text-[11px]">Paket Rapi · 20 hal · 5 BAB · Reguler</p>
							<p class="font-mono font-extrabold text-base text-[#FEF08A] mt-1 tabular-nums">{formatIdr(simRapiReguler)}</p>
						</div>
						<div class="rounded-lg bg-[#1E293B] border border-[#334155] p-3">
							<p class="text-slate-300 text-[11px]">Paket Lengkap · 30 hal · 6 BAB · Prioritas</p>
							<p class="font-mono font-extrabold text-base text-white mt-1 tabular-nums">{formatIdr(simLengkapPrioritas)}</p>
						</div>
						<div class="rounded-lg bg-[#1E293B] border border-[#334155] p-3">
							<p class="text-slate-300 text-[11px]">Paket Lengkap · 30 hal · 6 BAB · Express</p>
							<p class="font-mono font-extrabold text-base text-emerald-300 mt-1 tabular-nums">{formatIdr(simLengkapExpress)}</p>
						</div>
					</div>
				</div>

				{#if pricingConfig?.updated_at}
					<p class="text-[11px]" style="color: var(--ink-faint);">
						Terakhir diubah {formatRelativeTime(pricingConfig.updated_at)} oleh {pricingConfig.updated_by ?? 'admin'}.
					</p>
				{/if}

				<div class="flex flex-wrap items-center justify-between gap-2 pt-2 border-t" style="border-color: var(--border-hairline);">
					<button
						type="button"
						onclick={handleResetPricing}
						disabled={savingPricing}
						class="btn-ghost text-xs"
					>
						<RotateCcw class="h-3.5 w-3.5" />
						Reset Default
					</button>
					<div class="flex items-center gap-2">
						<button type="button" onclick={() => (showPricingModal = false)} class="btn-ghost text-xs">
							Batal
						</button>
						<button type="submit" disabled={savingPricing} class="btn-cobalt text-xs">
							<Save class="h-3.5 w-3.5" />
							{savingPricing ? 'Menyimpan...' : 'Simpan Tarif'}
						</button>
					</div>
				</div>
			</form>
		</div>
	</div>
{/if}
