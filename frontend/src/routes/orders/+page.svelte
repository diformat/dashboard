<script lang="ts">
	import { onMount } from 'svelte';
	import { api } from '#lib/api.ts';
	import {
		copyToClipboard,
		formatIdr,
		formatRelativeTime,
		formatShortDate,
		ORDER_STATUS_META
	} from '#lib/format.ts';
	import { inbox } from '#lib/stores/inbox.svelte.ts';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import type {
		Order,
		OrderStatsResponse,
		OrderStatus,
		PackageType,
		ReportType
	} from '#lib/types.ts';
	import {
		CalendarClock,
		FileText,
		Plus,
		Search,
		Sparkles,
		X,
		ArrowRight,
		CheckCircle2,
		Link2
	} from 'lucide-svelte';

	let orders = $state<Order[]>([]);
	let stats = $state<OrderStatsResponse | null>(null);
	let loading = $state(true);

	let statusFilter = $state<string>('all');
	let reportFilter = $state<string>('all');
	let searchQuery = $state('');

	let showCreateModal = $state(false);
	let creating = $state(false);
	let newClientName = $state('');
	let newClientWa = $state('');
	let newReportType = $state<ReportType>('pkl');
	let newPackageType = $state<PackageType>('paket_lengkap');
	let newDeadlineLocal = $state(defaultDeadline());
	let newRawNotes = $state('');
	let newGuidelineText = $state('');
	let newRawDocx = $state<File | null>(null);
	let newGuidelineFile = $state<File | null>(null);
	let newPhotos = $state<File[]>([]);

	const statusKeys: OrderStatus[] = [
		'intake_pending',
		'quoted',
		'outline_approval',
		'drafting',
		'qa_review',
		'ready_to_send',
		'completed_acc'
	];

	function defaultDeadline(): string {
		const dt = new Date(Date.now() + 4 * 24 * 60 * 60 * 1000);
		const pad = (n: number) => String(n).padStart(2, '0');
		return `${dt.getFullYear()}-${pad(dt.getMonth() + 1)}-${pad(dt.getDate())}T17:00`;
	}

	async function loadData() {
		loading = true;
		try {
			const [listRes, statsRes] = await Promise.all([
				api.listOrders({
					status: statusFilter !== 'all' ? statusFilter : undefined,
					report_type: reportFilter !== 'all' ? reportFilter : undefined,
					q: searchQuery.trim() || undefined,
					sort: 'created_desc'
				}),
				api.ordersStats()
			]);
			orders = listRes.items;
			stats = statsRes;
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memuat daftar order');
		} finally {
			loading = false;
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
		creating = true;
		try {
			const fd = new FormData();
			fd.set('client_name', newClientName.trim());
			fd.set('client_wa', newClientWa.trim());
			fd.set('report_type', newReportType);
			fd.set('package_type', newPackageType);
			fd.set('deadline_at', new Date(newDeadlineLocal).toISOString());
			fd.set('raw_notes', newRawNotes.trim());
			fd.set('guideline_text', newGuidelineText.trim());
			if (newRawDocx) fd.append('raw_docx', newRawDocx);
			if (newGuidelineFile) fd.append('guideline', newGuidelineFile);
			for (const p of newPhotos) fd.append('photos', p);

			const created = await api.createOrder(fd);
			toast.success(`Order ${created.order_code} dibuat & Agent 1 sudah kirim quote ke Inbox!`);
			showCreateModal = false;
			newClientName = '';
			newClientWa = '';
			newRawNotes = '';
			newGuidelineText = '';
			newRawDocx = null;
			newGuidelineFile = null;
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
				Divisi Workers · Produksi Laporan &amp; Dokumen
			</span>
			<h1 class="text-3xl sm:text-4xl font-extrabold tracking-[-0.03em] leading-[1.1]" style="color: var(--ink-primary);">
				Laporan kerja <span class="stabilo-mark">tim Workers.</span>
			</h1>
			<p class="text-sm max-w-2xl" style="color: var(--ink-muted);">
				Tim Workers menyiapkan analisis panduan, estimasi WA, outline, file .docx presisi, dan cek QA—kamu sebagai Manager pegang tombol ACC di setiap tahap.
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
			<button type="button" onclick={() => (showCreateModal = true)} class="btn-cobalt">
				<Plus class="h-4 w-4" />
				Input Order
			</button>
		</div>
	</div>

	<!-- Dark Ink 7-Stage Pipeline Strip -->
	<div class="rounded-2xl border border-[#334155] bg-[#0F172A] p-4 sm:p-5 text-white shadow-lg space-y-3.5">
		<div class="flex flex-wrap items-center justify-between gap-2">
			<div class="flex items-center gap-2">
				<Sparkles class="h-4 w-4 text-[#FEF08A]" />
				<span class="text-[11px] font-bold uppercase tracking-[0.08em] text-[#93C5FD]">
					7 Tahap Produksi Tim Workers · Klik tahap untuk filter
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

		<div class="grid grid-cols-2 sm:grid-cols-4 lg:grid-cols-8 gap-2">
			<button
				type="button"
				onclick={() => {
					statusFilter = 'all';
					loadData();
				}}
				class="rounded-xl border px-3 py-2.5 text-left transition-all cursor-pointer {statusFilter === 'all'
					? 'bg-[#2563EB] border-[#60A5FA] text-white'
					: 'bg-[#1E293B] border-[#334155] text-slate-200 hover:border-[#93C5FD]'}"
			>
				<p class="text-[10px] font-bold uppercase tracking-[0.06em] opacity-80">Semua</p>
				<p class="text-xl font-extrabold tabular-nums mt-0.5">{stats?.total_orders ?? 0}</p>
			</button>

			{#each statusKeys as key (key)}
				<button
					type="button"
					onclick={() => {
						statusFilter = key;
						loadData();
					}}
					class="rounded-xl border px-3 py-2.5 text-left transition-all cursor-pointer {statusFilter === key
						? 'bg-[#2563EB] border-[#60A5FA] text-white'
						: 'bg-[#1E293B] border-[#334155] text-slate-200 hover:border-[#93C5FD]'}"
				>
					<p class="text-[10px] font-bold uppercase tracking-[0.06em] opacity-80 truncate">
						{ORDER_STATUS_META[key].shortLabel}
					</p>
					<p class="text-xl font-extrabold tabular-nums mt-0.5">
						{stats?.by_status[key] ?? 0}
					</p>
				</button>
			{/each}
		</div>
	</div>

	<!-- Filters -->
	<div class="paper-card p-3.5 flex flex-col sm:flex-row gap-2.5">
		<div class="relative flex-1">
			<Search class="h-4 w-4 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" style="color: var(--ink-muted);" />
			<input
				type="search"
				class="archival-input pl-9"
				placeholder="Cari kode order, nama klien, atau catatan..."
				bind:value={searchQuery}
				oninput={() => loadData()}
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
	{:else if orders.length === 0}
		<div class="paper-card p-10 text-center space-y-3">
			<FileText class="h-8 w-8 mx-auto" style="color: var(--ink-muted);" />
			<h2 class="font-extrabold text-base" style="color: var(--ink-primary);">Belum ada order di filter ini</h2>
			<p class="text-sm max-w-md mx-auto" style="color: var(--ink-muted);">
				Bagikan link publik <span class="font-mono font-bold">/order</span> ke klien atau klik <strong>Input Order</strong> untuk memasukkan bahan secara cepat.
			</p>
		</div>
	{:else}
		<div class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
			{#each orders as o (o.id)}
				<a
					href="/orders/{o.id}"
					class="paper-card paper-card-interactive p-5 flex flex-col justify-between gap-4 no-underline"
				>
					<div class="space-y-3">
						<div class="flex items-start justify-between gap-2">
							<span class="font-mono text-xs font-extrabold px-2 py-0.5 rounded-md" style="background-color: var(--bg-subtle); color: var(--ink-primary);">
								{o.order_code}
							</span>
							<span class="pill-label text-[10px]" style={statusBadgeStyle(o.status)}>
								{ORDER_STATUS_META[o.status]?.shortLabel ?? o.status}
							</span>
						</div>

						<div>
							<h3 class="font-extrabold text-base leading-snug" style="color: var(--ink-primary);">
								{o.client_name}
							</h3>
							<p class="text-xs mt-0.5 font-medium uppercase" style="color: var(--ink-muted);">
								{o.report_type} · {o.package_type === 'paket_lengkap' ? 'Paket Lengkap' : 'Paket Rapi'}
							</p>
						</div>

						{#if o.extracted_guideline}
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
							<option value="paket_rapi">Paket Rapi</option>
							<option value="paket_lengkap">Paket Lengkap</option>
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

				<div class="grid grid-cols-1 sm:grid-cols-3 gap-2.5 text-xs">
					<label class="rounded-xl border border-dashed p-3 cursor-pointer" style="border-color: var(--border-strong);">
						<span class="font-bold block" style="color: var(--ink-primary);">.docx mentah</span>
						<span class="truncate block" style="color: var(--ink-muted);">{newRawDocx?.name ?? 'Pilih file...'}</span>
						<input type="file" accept=".docx,.doc,.txt" class="hidden" onchange={(e) => (newRawDocx = (e.currentTarget as HTMLInputElement).files?.[0] ?? null)} />
					</label>
					<label class="rounded-xl border border-dashed p-3 cursor-pointer" style="border-color: var(--border-strong);">
						<span class="font-bold block" style="color: var(--ink-primary);">Buku Panduan</span>
						<span class="truncate block" style="color: var(--ink-muted);">{newGuidelineFile?.name ?? 'Pilih file...'}</span>
						<input type="file" accept=".pdf,.docx,.txt,.md" class="hidden" onchange={(e) => (newGuidelineFile = (e.currentTarget as HTMLInputElement).files?.[0] ?? null)} />
					</label>
					<label class="rounded-xl border border-dashed p-3 cursor-pointer" style="border-color: var(--border-strong);">
						<span class="font-bold block" style="color: var(--ink-primary);">Foto Kegiatan</span>
						<span class="truncate block" style="color: var(--ink-muted);">{newPhotos.length > 0 ? `${newPhotos.length} foto` : 'Pilih foto...'}</span>
						<input type="file" accept="image/*" multiple class="hidden" onchange={(e) => (newPhotos = Array.from((e.currentTarget as HTMLInputElement).files ?? []))} />
					</label>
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
