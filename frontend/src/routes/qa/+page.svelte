<script lang="ts">
	import { onMount } from 'svelte';
	import { api } from '#lib/api.ts';
	import {
		DIVISION_META,
		extractOrderNotificationMeta,
		formatBytes,
		formatRelativeTime,
		formatShortDate,
		isOrderInQaStage,
		ORDER_STATUS_META
	} from '#lib/format.ts';
	import DivisionIcon from '#lib/components/DivisionIcon.svelte';
	import { inbox } from '#lib/stores/inbox.svelte.ts';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import type { Order, OrderStatsResponse, PermissionRequest } from '#lib/types.ts';
	import {
		AlertTriangle,
		ArrowRight,
		CalendarClock,
		CheckCircle2,
		Clock,
		Download,
		ExternalLink,
		FileCheck,
		FileText,
		RefreshCw,
		Search,
		Sparkles,
		User,
		XCircle
	} from 'lucide-svelte';

	type QaFilter = 'all' | 'review' | 'ready' | 'completed';

	let orders = $state<Order[]>([]);
	let stats = $state<OrderStatsResponse | null>(null);
	let loading = $state(true);
	let filter = $state<QaFilter>('all');
	let searchQuery = $state('');
	let busyOrderId = $state<string | null>(null);
	let downloadingId = $state<string | null>(null);
	let busyPermId = $state<string | null>(null);

	const qaOrders = $derived(orders.filter(isOrderInQaStage));

	const filteredOrders = $derived.by(() => {
		const q = searchQuery.trim().toLowerCase();
		return qaOrders.filter((o) => {
			if (filter === 'review' && o.status !== 'qa_review' && o.status !== 'drafting') {
				return false;
			}
			if (filter === 'ready' && o.status !== 'ready_to_send') {
				return false;
			}
			if (filter === 'completed' && o.status !== 'completed_acc') {
				return false;
			}
			if (!q) return true;
			return (
				o.client_name.toLowerCase().includes(q) ||
				o.order_code.toLowerCase().includes(q) ||
				(o.major ?? '').toLowerCase().includes(q) ||
				(o.institution_name ?? '').toLowerCase().includes(q) ||
				(o.generated_docx_filename ?? '').toLowerCase().includes(q)
			);
		});
	});

	const countReview = $derived.by(() => {
		if (stats) {
			return (
				stats.by_status.qa_review +
				qaOrders.filter((o) => o.status === 'drafting').length
			);
		}
		return qaOrders.filter((o) => o.status === 'qa_review' || o.status === 'drafting').length;
	});
	const countReady = $derived(
		stats ? stats.by_status.ready_to_send : qaOrders.filter((o) => o.status === 'ready_to_send').length
	);
	const countCompleted = $derived(
		stats ? stats.by_status.completed_acc : qaOrders.filter((o) => o.status === 'completed_acc').length
	);
	const countDocxBuilt = $derived(qaOrders.filter((o) => Boolean(o.generated_docx_filename)).length);

	const qaPendingEntries = $derived(
		inbox.pendingItems
			.filter((item) => item.gate_type === 'order_qa')
			.map((item) => ({
				item,
				orderMeta: extractOrderNotificationMeta(item)
			}))
	);

	function deadlineUrgency(iso: string): 'overdue' | 'soon' | 'normal' {
		const dt = new Date(iso);
		if (Number.isNaN(dt.getTime())) return 'normal';
		const diff = dt.getTime() - Date.now();
		if (diff < 0) return 'overdue';
		if (diff <= 48 * 3600 * 1000) return 'soon';
		return 'normal';
	}

	function deadlineStyle(urgency: 'overdue' | 'soon' | 'normal' | 'none'): string {
		if (urgency === 'overdue') {
			return 'background-color: var(--danger-soft); color: var(--danger); border-color: var(--danger-border);';
		}
		if (urgency === 'soon') {
			return 'background-color: rgba(245, 158, 11, 0.16); color: #B45309; border-color: rgba(245, 158, 11, 0.35);';
		}
		return 'background-color: var(--bg-elevated); color: var(--ink-secondary); border-color: var(--border-hairline);';
	}

	function statusPillStyle(status: string): string {
		if (status === 'completed_acc') {
			return 'background-color: var(--success-soft); color: var(--success); border: 1px solid var(--success-border);';
		}
		if (status === 'ready_to_send') {
			return 'background-color: rgba(13, 148, 136, 0.15); color: #0D9488; border: 1px solid rgba(13, 148, 136, 0.35);';
		}
		if (status === 'qa_review') {
			return 'background-color: #FEF08A; color: #0F172A; border: 1px solid #FDE047;';
		}
		return 'background-color: var(--accent-soft); color: var(--accent-text); border: 1px solid var(--accent-soft-border);';
	}

	async function loadData() {
		loading = true;
		try {
			const [listRes, statsRes] = await Promise.all([
				api.listOrders({
					status: 'qa_review,ready_to_send,completed_acc,drafting',
					limit: 100,
					sort: 'deadline_asc'
				}),
				api.ordersStats(),
				inbox.refresh()
			]);
			orders = listRes.items;
			stats = statsRes;
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memuat antrean Divisi QA');
		} finally {
			loading = false;
		}
	}

	async function handleDownloadDocx(order: Order) {
		downloadingId = order.id;
		try {
			const { blob, filename } = await api.downloadOrderDocxBlob(order.id);
			const url = URL.createObjectURL(blob);
			const a = document.createElement('a');
			a.href = url;
			a.download = filename || order.generated_docx_filename || `${order.order_code}.docx`;
			document.body.appendChild(a);
			a.click();
			document.body.removeChild(a);
			URL.revokeObjectURL(url);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal mengunduh file .docx');
		} finally {
			downloadingId = null;
		}
	}

	async function handleRunQa(order: Order) {
		busyOrderId = order.id;
		try {
			const updated = await api.runOrderQa(order.id);
			toast.success(
				`Audit QA ${updated.order_code} selesai${updated.qa_report ? ` (Skor ${updated.qa_report.score}/100)` : ''}!`
			);
			await loadData();
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal menjalankan audit QA');
		} finally {
			busyOrderId = null;
		}
	}

	async function handleDecideQa(item: PermissionRequest, decision: 'approve' | 'reject') {
		busyPermId = item.id;
		try {
			await inbox.decideAndRefresh(item.id, decision);
			toast.success(
				decision === 'approve'
					? `Dokumen ${item.title} lolos QA → Siap Kirim!`
					: `Dokumen ${item.title} dikembalikan untuk revisi.`
			);
			await loadData();
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memproses keputusan QA');
		} finally {
			busyPermId = null;
		}
	}

	onMount(() => {
		loadData();
	});
</script>

<svelte:head>
	<title>QA · Dokumen Jadi — diformat.id Executive Dashboard</title>
</svelte:head>

<div class="space-y-6">
	<!-- Header -->
	<div class="flex flex-col md:flex-row md:items-end justify-between gap-4">
		<div class="space-y-2">
			<span
				class="pill-label border"
				style="background-color: {DIVISION_META.qa.badgeBg}; color: {DIVISION_META.qa.badgeText}; border-color: {DIVISION_META.qa.badgeBorder};"
			>
				<FileCheck class="h-3.5 w-3.5" />
				Divisi QA · Audit Dokumen Jadi (.docx)
			</span>
			<h1 class="text-3xl sm:text-4xl font-extrabold tracking-[-0.03em] leading-[1.1]" style="color: var(--ink-primary);">
				Audit &amp; validasi <span class="stabilo-mark">dokumen jadi.</span>
			</h1>
			<p class="text-sm max-w-2xl" style="color: var(--ink-muted);">
				Khusus order yang sudah menghasilkan file <strong>.docx</strong> atau masuk tahap review QA hingga ACC klien. Terpisah dari antrean data mentah di Divisi Workers walau berada dalam satu pipeline yang sama.
			</p>
		</div>

		<div class="flex flex-wrap items-center gap-2 shrink-0">
			<a href="/orders" class="btn-ghost">
				Lihat Data Mentah (Workers)
				<ArrowRight class="h-4 w-4" />
			</a>
			<button type="button" onclick={() => loadData()} class="btn-cobalt">
				<RefreshCw class="h-4 w-4" />
				Refresh
			</button>
		</div>
	</div>

	<!-- KPI Strip -->
	<div class="grid grid-cols-2 lg:grid-cols-4 gap-3.5">
		<div class="paper-card p-4 space-y-1.5">
			<div class="flex items-center justify-between gap-2">
				<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
					Menunggu Audit QA
				</span>
				<span class="h-7 w-7 rounded-lg inline-flex items-center justify-center bg-[#FEF08A] text-[#0F172A]">
					<Clock class="h-4 w-4" />
				</span>
			</div>
			<p class="text-2xl sm:text-3xl font-extrabold tabular-nums" style="color: var(--ink-primary);">
				{countReview}
			</p>
			<p class="text-[11px]" style="color: var(--ink-muted);">
				Status QA Review &amp; draft ber-.docx
			</p>
		</div>

		<div class="paper-card p-4 space-y-1.5">
			<div class="flex items-center justify-between gap-2">
				<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
					Lolos · Siap Kirim
				</span>
				<DivisionIcon division="qa" size="sm" badge />
			</div>
			<p class="text-2xl sm:text-3xl font-extrabold tabular-nums" style="color: var(--ink-primary);">
				{countReady}
			</p>
			<p class="text-[11px]" style="color: var(--ink-muted);">
				Siap dikirim ke WhatsApp klien
			</p>
		</div>

		<div class="paper-card p-4 space-y-1.5">
			<div class="flex items-center justify-between gap-2">
				<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
					Selesai (ACC)
				</span>
				<span class="h-7 w-7 rounded-lg inline-flex items-center justify-center" style="background-color: var(--success-soft); color: var(--success);">
					<CheckCircle2 class="h-4 w-4" />
				</span>
			</div>
			<p class="text-2xl sm:text-3xl font-extrabold tabular-nums" style="color: var(--ink-primary);">
				{countCompleted}
			</p>
			<p class="text-[11px]" style="color: var(--ink-muted);">
				Siap masuk flywheel riset anonim
			</p>
		</div>

		<div class="paper-card p-4 space-y-1.5">
			<div class="flex items-center justify-between gap-2">
				<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
					Total Dokumen .docx
				</span>
				<span class="h-7 w-7 rounded-lg inline-flex items-center justify-center" style="background-color: var(--accent-soft); color: var(--accent-text);">
					<FileText class="h-4 w-4" />
				</span>
			</div>
			<p class="text-2xl sm:text-3xl font-extrabold tabular-nums" style="color: var(--ink-primary);">
				{countDocxBuilt}
			</p>
			<p class="text-[11px]" style="color: var(--ink-muted);">
				{stats ? `dari ${stats.total_orders} total order pipeline` : 'Memuat metrik'}
			</p>
		</div>
	</div>

	<!-- Pending QA Approvals Strip -->
	{#if qaPendingEntries.length > 0}
		<section class="paper-card p-5 space-y-3 border-2" style="border-color: rgba(13, 148, 136, 0.35);">
			<div class="flex items-center justify-between gap-2">
				<h2 class="text-sm sm:text-base font-extrabold flex items-center gap-2" style="color: var(--ink-primary);">
					<DivisionIcon division="qa" size="sm" badge />
					Antrean ACC QA
					<span class="rounded-full bg-[#FEF08A] text-[#0F172A] px-2 py-0.5 text-[10px] font-extrabold tabular-nums">
						{qaPendingEntries.length}
					</span>
				</h2>
				<a href="/inbox" class="text-xs font-bold hover:underline" style="color: var(--accent-text);">
					Lihat semua di Inbox
				</a>
			</div>

			<div class="space-y-2.5">
				{#each qaPendingEntries as entry (entry.item.id)}
					<div class="rounded-xl border p-3.5 flex flex-col lg:flex-row lg:items-center justify-between gap-3" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
						<div class="grid grid-cols-1 sm:grid-cols-3 gap-2.5 flex-1 min-w-0">
							<div class="min-w-0">
								<p class="text-[9.5px] font-extrabold uppercase tracking-[0.06em] inline-flex items-center gap-1" style="color: var(--ink-muted);">
									<User class="h-3 w-3" /> Klien
								</p>
								<p class="text-sm font-extrabold truncate" style="color: var(--ink-primary);">
									{entry.orderMeta?.clientName ?? entry.item.title}
								</p>
								{#if entry.orderMeta?.orderCode}
									<p class="font-mono text-[10.5px] font-bold" style="color: var(--accent-text);">
										{entry.orderMeta.orderCode}
									</p>
								{/if}
							</div>

							<div class="min-w-0">
								<p class="text-[9.5px] font-extrabold uppercase tracking-[0.06em] inline-flex items-center gap-1" style="color: var(--ink-muted);">
									<CalendarClock class="h-3 w-3" /> Deadline
								</p>
								<p class="text-sm font-extrabold truncate" style="color: {entry.orderMeta?.deadlineUrgency === 'overdue' ? 'var(--danger)' : entry.orderMeta?.deadlineUrgency === 'soon' ? '#B45309' : 'var(--ink-primary)'};">
									{entry.orderMeta?.deadlineAt ? formatShortDate(entry.orderMeta.deadlineAt) : '—'}
								</p>
							</div>

							<div class="min-w-0">
								<p class="text-[9.5px] font-extrabold uppercase tracking-[0.06em] inline-flex items-center gap-1" style="color: #0D9488;">
									<FileText class="h-3 w-3" /> Dokumen Jadi
								</p>
								<p class="text-sm font-extrabold truncate" style="color: var(--ink-primary);">
									{entry.orderMeta?.documentLabel ?? entry.item.summary}
								</p>
							</div>
						</div>

						<div class="flex flex-wrap items-center gap-1.5 shrink-0">
							<a href="/orders/{entry.item.entity_id}" class="btn-ghost text-xs py-1.5 px-2.5">
								Detail
								<ExternalLink class="h-3.5 w-3.5" />
							</a>
							<button
								type="button"
								disabled={busyPermId === entry.item.id}
								onclick={() => handleDecideQa(entry.item, 'reject')}
								class="btn-danger text-xs py-1.5 px-2.5"
							>
								<XCircle class="h-3.5 w-3.5" />
								Revisi
							</button>
							<button
								type="button"
								disabled={busyPermId === entry.item.id}
								onclick={() => handleDecideQa(entry.item, 'approve')}
								class="btn-cobalt text-xs py-1.5 px-3"
							>
								<CheckCircle2 class="h-3.5 w-3.5" />
								ACC → Siap Kirim
							</button>
						</div>
					</div>
				{/each}
			</div>
		</section>
	{/if}

	<!-- Filter & Search -->
	<div class="paper-card p-3.5 flex flex-col sm:flex-row sm:items-center justify-between gap-2.5">
		<div class="flex flex-wrap items-center gap-1.5">
			{#each [
				{ id: 'all', label: `Semua Dokumen Jadi (${qaOrders.length})` },
				{ id: 'review', label: `Menunggu QA (${countReview})` },
				{ id: 'ready', label: `Siap Kirim (${countReady})` },
				{ id: 'completed', label: `Selesai ACC (${countCompleted})` }
			] as tab (tab.id)}
				<button
					type="button"
					onclick={() => (filter = tab.id as QaFilter)}
					class="segmented-pill {filter === tab.id ? 'segmented-pill-active' : ''}"
				>
					{tab.label}
				</button>
			{/each}
		</div>

		<div class="relative sm:w-64">
			<Search class="h-4 w-4 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" style="color: var(--ink-muted);" />
			<input
				type="search"
				class="archival-input pl-9 text-xs"
				placeholder="Cari klien, kode, file .docx..."
				bind:value={searchQuery}
			/>
		</div>
	</div>

	<!-- QA Document Cards -->
	{#if loading}
		<div class="paper-card p-10 text-center text-sm" style="color: var(--ink-muted);">
			Memuat daftar dokumen jadi untuk Divisi QA...
		</div>
	{:else if filteredOrders.length === 0}
		<div class="paper-card p-10 text-center space-y-2.5">
			<FileCheck class="h-8 w-8 mx-auto" style="color: var(--ink-muted);" />
			<h2 class="font-extrabold text-base" style="color: var(--ink-primary);">
				Belum ada dokumen jadi di filter ini
			</h2>
			<p class="text-sm max-w-md mx-auto" style="color: var(--ink-muted);">
				Order yang masih berupa data mentah atau belum menghasilkan file `.docx` dapat dipantau di halaman <a href="/orders" class="font-bold underline" style="color: var(--accent-text);">Divisi Workers</a>.
			</p>
		</div>
	{:else}
		<div class="grid grid-cols-1 md:grid-cols-2 gap-4">
			{#each filteredOrders as order (order.id)}
				<article class="paper-card p-5 flex flex-col justify-between gap-4">
					<div class="space-y-3">
						<!-- Top bar: Client Name, Order Code, Status -->
						<div class="flex items-start justify-between gap-3">
							<div class="min-w-0 space-y-0.5">
								<div class="flex flex-wrap items-center gap-2">
									<span class="font-mono text-xs font-extrabold px-2 py-0.5 rounded-md" style="background-color: var(--bg-subtle); color: var(--ink-primary);">
										{order.order_code}
									</span>
									<span class="pill-label text-[10px]" style={statusPillStyle(order.status)}>
										{ORDER_STATUS_META[order.status]?.label ?? order.status}
									</span>
								</div>
								<h3 class="text-lg font-extrabold leading-tight pt-1 truncate" style="color: var(--ink-primary);">
									{order.client_name}
								</h3>
								<p class="text-xs font-medium uppercase" style="color: var(--ink-muted);">
									{order.report_type} · {order.package_type === 'paket_lengkap' ? 'Paket Lengkap' : 'Paket Rapi'}
								</p>
								{#if order.major || order.institution_name}
									<p class="text-[11px] truncate" style="color: var(--ink-secondary);">
										{[order.major, order.institution_name].filter(Boolean).join(' · ')}
									</p>
								{/if}
							</div>

							<span
								class="inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 text-[11px] font-bold shrink-0"
								style={deadlineStyle(deadlineUrgency(order.deadline_at))}
								title={formatShortDate(order.deadline_at)}
							>
								<CalendarClock class="h-3.5 w-3.5" />
								{formatRelativeTime(order.deadline_at)}
							</span>
						</div>

						<!-- Built DOCX Box -->
						<div class="rounded-xl border p-3 space-y-2" style="border-color: rgba(13, 148, 136, 0.30); background-color: rgba(13, 148, 136, 0.07);">
							<div class="flex items-center justify-between gap-2">
								<div class="flex items-center gap-2 min-w-0">
									<FileText class="h-4 w-4 shrink-0" style="color: #0D9488;" />
									<span class="text-xs sm:text-sm font-extrabold truncate" style="color: var(--ink-primary);">
										{order.generated_docx_filename ?? 'File .docx belum terlampir'}
									</span>
								</div>
								{#if order.generated_docx_size_bytes}
									<span class="text-[10.5px] font-mono font-bold shrink-0" style="color: var(--ink-muted);">
										{formatBytes(order.generated_docx_size_bytes)}
									</span>
								{/if}
							</div>

							<div class="flex flex-wrap items-center gap-2 text-[11px]">
								{#if order.qa_report}
									<span
										class="rounded-full px-2 py-0.5 font-extrabold tabular-nums"
										style={order.qa_report.score >= 80
											? 'background-color: var(--success-soft); color: var(--success);'
											: 'background-color: #FEF08A; color: #0F172A;'}
									>
										Skor QA: {order.qa_report.score}/100
									</span>
									{#if order.qa_report.confirmation_markers.length > 0}
										<span class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-bold" style="background-color: rgba(245, 158, 11, 0.16); color: #B45309;">
											<AlertTriangle class="h-3 w-3" />
											{order.qa_report.confirmation_markers.length} konfirmasi klien
										</span>
									{/if}
								{:else}
									<span class="font-semibold" style="color: var(--ink-muted);">
										Belum dijalankan audit QA
									</span>
								{/if}

								{#if order.files.filter((f) => f.file_kind === 'qa_preview').length > 0}
									<span class="rounded-full px-2 py-0.5 font-bold tabular-nums" style="background-color: var(--bg-elevated); color: var(--ink-secondary); border: 1px solid var(--border-hairline);">
										{order.files.filter((f) => f.file_kind === 'qa_preview').length} preview hal
									</span>
								{/if}
							</div>
						</div>
					</div>

					<!-- Actions -->
					<div class="flex flex-wrap items-center justify-between gap-2 pt-3 border-t" style="border-color: var(--border-hairline);">
						<div class="flex flex-wrap items-center gap-1.5">
							{#if order.generated_docx_filename}
								<button
									type="button"
									disabled={downloadingId === order.id}
									onclick={() => handleDownloadDocx(order)}
									class="btn-ghost text-xs py-1.5 px-2.5"
								>
									<Download class="h-3.5 w-3.5" />
									{downloadingId === order.id ? 'Unduh...' : 'Unduh .docx'}
								</button>
							{/if}

							{#if order.status !== 'completed_acc' && order.generated_docx_filename && order.draft_sections && order.draft_sections.length > 0}
								<button
									type="button"
									disabled={busyOrderId === order.id}
									onclick={() => handleRunQa(order)}
									class="btn-ghost text-xs py-1.5 px-2.5"
								>
									<Sparkles class="h-3.5 w-3.5" />
									{busyOrderId === order.id ? 'Audit...' : 'Audit QA Ulang'}
								</button>
							{/if}
						</div>

						<a href="/orders/{order.id}" class="btn-cobalt text-xs py-1.5 px-3 shrink-0">
							Buka Detail &amp; Preview
							<ArrowRight class="h-3.5 w-3.5" />
						</a>
					</div>
				</article>
			{/each}
		</div>
	{/if}
</div>
