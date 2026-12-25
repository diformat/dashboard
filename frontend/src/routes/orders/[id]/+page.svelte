<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import { api } from '#lib/api.ts';
	import {
		copyToClipboard,
		formatBytes,
		formatIdr,
		formatRelativeTime,
		formatShortDate,
		GATE_TYPE_META,
		ORDER_STATUS_META,
		toWaLink
	} from '#lib/format.ts';
	import { inbox } from '#lib/stores/inbox.svelte.ts';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import type { OrderDetail, OrderStatus } from '#lib/types.ts';
	import {
		ArrowLeft,
		CheckCircle2,
		Copy,
		Download,
		ExternalLink,
		FileCheck2,
		FileText,
		Inbox,
		Lock,
		MessageSquare,
		Play,
		ShieldAlert,
		ShieldCheck,
		Sparkles,
		Trash2,
		AlertTriangle
	} from 'lucide-svelte';

	const orderId = $derived(page.params.id ?? '');
	let order = $state<OrderDetail | null>(null);
	let loading = $state(true);
	let busyAction = $state<string | null>(null);
	let copiedWa = $state(false);
	let copiedMissingWa = $state(false);
	let showDeleteConfirm = $state(false);

	const pipelineSteps: OrderStatus[] = [
		'intake_pending',
		'quoted',
		'outline_approval',
		'drafting',
		'qa_review',
		'ready_to_send',
		'completed_acc'
	];

	const activeIdx = $derived(order ? pipelineSteps.indexOf(order.status) : 0);
	const canBuildDocx = $derived(
		order !== null &&
			!['intake_pending', 'quoted', 'outline_approval'].includes(order.status) &&
			order.outline !== null
	);
	const clientFiles = $derived((order?.files ?? []).filter((f) => f.file_kind !== 'qa_preview'));
	const qaPreviewFiles = $derived((order?.files ?? []).filter((f) => f.file_kind === 'qa_preview'));
	const qaMissingItemsWa = $derived.by(() => {
		const perm = order?.pending_permissions?.find((p) => p.gate_type === 'order_qa');
		const raw = perm?.payload?.missing_items_wa;
		return typeof raw === 'string' && raw.trim().length > 0 ? raw : null;
	});
	const draftMarkerRegex = /(\[PERLU KONFIRMASI KLIEN[^\]]*\])/gi;

	function splitMarkers(text: string): { text: string; highlight: boolean }[] {
		const parts = text.split(draftMarkerRegex);
		return parts
			.filter((p) => p.length > 0)
			.map((p) => ({
				text: p,
				highlight: p.toUpperCase().startsWith('[PERLU KONFIRMASI KLIEN')
			}));
	}

	async function loadOrder() {
		if (!orderId) return;
		loading = true;
		try {
			order = await api.getOrder(orderId);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memuat detail order');
		} finally {
			loading = false;
		}
	}

	async function runAction(actionKey: string, fn: () => Promise<OrderDetail>, successMsg: string) {
		busyAction = actionKey;
		try {
			order = await fn();
			toast.success(successMsg);
			await inbox.refresh();
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Proses gagal dijalankan');
		} finally {
			busyAction = null;
		}
	}

	async function handleCopyWa() {
		if (!order?.wa_reply_draft) return;
		if (await copyToClipboard(order.wa_reply_draft)) {
			copiedWa = true;
			toast.success('Draft balasan WA disalin');
			setTimeout(() => (copiedWa = false), 1600);
		}
	}

	async function handleCopyMissingWa() {
		if (!qaMissingItemsWa) return;
		if (await copyToClipboard(qaMissingItemsWa)) {
			copiedMissingWa = true;
			toast.success('Checklist konfirmasi WA disalin');
			setTimeout(() => (copiedMissingWa = false), 1600);
		}
	}

	async function handleDownloadDocx() {
		if (!order) return;
		busyAction = 'download';
		try {
			const { blob, filename } = await api.downloadOrderDocxBlob(order.id);
			const url = URL.createObjectURL(blob);
			const a = document.createElement('a');
			a.href = url;
			a.download = filename;
			document.body.appendChild(a);
			a.click();
			document.body.removeChild(a);
			URL.revokeObjectURL(url);
			toast.success(`Mengunduh ${filename}`);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal mengunduh .docx');
		} finally {
			busyAction = null;
		}
	}

	async function handleFlywheel() {
		if (!order) return;
		busyAction = 'flywheel';
		try {
			const idea = await api.triggerOrderFlywheel(order.id);
			toast.success(`Studi kasus anonim "${idea.title}" masuk ke Research & Ide!`);
			await Promise.all([loadOrder(), inbox.refresh()]);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal mengirim ke Tim Riset');
		} finally {
			busyAction = null;
		}
	}

	async function handleDelete() {
		if (!order) return;
		busyAction = 'delete';
		try {
			await api.deleteOrder(order.id);
			toast.success(`Order ${order.order_code} dihapus`);
			await inbox.refresh();
			goto('/orders');
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal menghapus order');
		} finally {
			busyAction = null;
		}
	}

	async function quickDecide(permId: string, decision: 'approve' | 'reject') {
		busyAction = `perm-${permId}`;
		try {
			await api.decidePermission(permId, decision);
			toast.success(decision === 'approve' ? 'Gerbang di-Approve!' : 'Gerbang ditolak / diminta revisi');
			await Promise.all([loadOrder(), inbox.refresh()]);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memproses keputusan');
		} finally {
			busyAction = null;
		}
	}

	onMount(() => {
		loadOrder();
	});
</script>

<svelte:head>
	<title>{order ? `${order.order_code} — Workers` : 'Detail Order'} — diformat.id</title>
</svelte:head>

<div class="space-y-6">
	<!-- Breadcrumb + Header -->
	<div class="flex flex-wrap items-center justify-between gap-3">
		<a href="/orders" class="btn-ghost text-xs py-1.5 px-3">
			<ArrowLeft class="h-3.5 w-3.5" />
			Kembali ke Tim Workers
		</a>
		{#if order}
			<div class="flex items-center gap-2">
				<a href="/inbox" class="btn-ghost text-xs py-1.5 px-3">
					<Inbox class="h-3.5 w-3.5" />
					Pusat Persetujuan
				</a>
				<button type="button" onclick={() => (showDeleteConfirm = true)} class="btn-danger text-xs py-1.5 px-3">
					<Trash2 class="h-3.5 w-3.5" />
					Hapus
				</button>
			</div>
		{/if}
	</div>

	{#if loading}
		<div class="paper-card p-8 text-center text-sm" style="color: var(--ink-muted);">
			Memuat workbench order...
		</div>
	{:else if !order}
		<div class="paper-card p-10 text-center space-y-2">
			<h1 class="text-lg font-extrabold" style="color: var(--ink-primary);">Order tidak ditemukan</h1>
			<a href="/orders" class="btn-cobalt mt-2 inline-flex">Kembali ke Tim Workers</a>
		</div>
	{:else}
		<!-- Order Summary Header -->
		<div class="paper-card p-5 sm:p-6 space-y-5">
			<div class="flex flex-col md:flex-row md:items-start justify-between gap-4">
				<div class="space-y-1.5">
					<div class="flex flex-wrap items-center gap-2">
						<span class="font-mono text-xs font-extrabold px-2.5 py-1 rounded-lg bg-[#0F172A] text-[#FEF08A]">
							{order.order_code}
						</span>
						<span class="pill-label pill-cobalt uppercase">
							{order.report_type} · {order.package_type === 'paket_lengkap' ? 'Paket Lengkap' : 'Paket Rapi'}
						</span>
						<span class="pill-label" style="background-color: var(--bg-subtle); color: var(--ink-primary);">
							{ORDER_STATUS_META[order.status]?.label ?? order.status}
						</span>
					</div>
					<h1 class="text-2xl sm:text-3xl font-extrabold tracking-[-0.02em]" style="color: var(--ink-primary);">
						{order.client_name}
					</h1>
					<p class="text-xs sm:text-sm" style="color: var(--ink-muted);">
						WA: <strong class="font-mono" style="color: var(--ink-secondary);">{order.client_wa}</strong>
						· Deadline: <strong style="color: var(--ink-secondary);">{formatShortDate(order.deadline_at)}</strong>
						({formatRelativeTime(order.deadline_at)})
					</p>
				</div>

				{#if order.quote_estimate}
					<div class="rounded-xl border px-4 py-3 text-left md:text-right shrink-0" style="border-color: var(--accent-soft-border); background-color: var(--accent-soft);">
						<p class="text-[10.5px] font-bold uppercase tracking-[0.08em]" style="color: var(--accent-text);">
							Estimasi Harga
						</p>
						<p class="text-xl font-extrabold tabular-nums mt-0.5" style="color: var(--ink-primary);">
							{formatIdr(order.quote_estimate.total_price_idr)}
						</p>
						<p class="text-[11px]" style="color: var(--ink-muted);">
							~{order.quote_estimate.estimated_pages} hal · Urgensi {order.quote_estimate.urgency_level}
						</p>
					</div>
				{/if}
			</div>

			<!-- 7-Step Visual Pipeline Stepper -->
			<div class="grid grid-cols-2 sm:grid-cols-4 lg:grid-cols-7 gap-2">
				{#each pipelineSteps as step, idx (step)}
					<div
						class="rounded-xl border px-2.5 py-2 text-center transition-colors"
						style={idx === activeIdx
							? 'background-color: var(--accent); border-color: var(--accent); color: #ffffff;'
							: idx < activeIdx
								? 'background-color: var(--accent-soft); border-color: var(--accent-soft-border); color: var(--accent-text);'
								: 'background-color: var(--bg-elevated); border-color: var(--border-hairline); color: var(--ink-muted);'}
					>
						<p class="text-[10px] font-mono opacity-75">0{idx + 1}</p>
						<p class="text-[11px] font-bold truncate">{ORDER_STATUS_META[step].shortLabel}</p>
					</div>
				{/each}
			</div>

			<!-- Pending Approvals Banner -->
			{#if order.pending_permissions.length > 0}
				<div class="rounded-2xl border p-4 space-y-3 bg-[#FEF08A]/25 border-[#FDE047] dark:bg-[#FEF08A]/10 dark:border-[#FEF08A]/35">
					{#each order.pending_permissions as perm (perm.id)}
						<div class="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
							<div class="space-y-0.5">
								<div class="flex flex-wrap items-center gap-2">
									<span class="rounded-full bg-[#FEF08A] text-[#0F172A] px-2 py-0.5 text-[10px] font-extrabold uppercase tracking-[0.06em]">
										{GATE_TYPE_META[perm.gate_type]?.badge ?? perm.gate_type}
									</span>
									<span class="text-sm font-extrabold" style="color: var(--ink-primary);">
										Laporan Tim Menunggu ACC Manager
									</span>
								</div>
								<p class="text-xs" style="color: var(--ink-secondary);">{perm.summary}</p>
							</div>
							<div class="flex items-center gap-2 shrink-0">
								<button
									type="button"
									disabled={busyAction !== null}
									onclick={() => quickDecide(perm.id, 'reject')}
									class="btn-danger text-xs py-1.5 px-3"
								>
									Revisi
								</button>
								<button
									type="button"
									disabled={busyAction !== null}
									onclick={() => quickDecide(perm.id, 'approve')}
									class="btn-cobalt text-xs py-1.5 px-3"
								>
									<CheckCircle2 class="h-3.5 w-3.5" />
									ACC
								</button>
							</div>
						</div>
					{/each}
				</div>
			{/if}
		</div>

		<!-- Main Grid: Workers Panels + Right Sidebar -->
		<div class="grid grid-cols-1 lg:grid-cols-12 gap-6 items-start">
			<div class="lg:col-span-8 space-y-6">
				<!-- PANEL 1: Workers — Estimator & Panduan -->
				<section class="paper-card p-5 sm:p-6 space-y-4">
					<div class="flex flex-wrap items-center justify-between gap-3">
						<div>
							<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--accent-text);">
								Tahap 1 · Workers (Estimator &amp; Panduan)
							</p>
							<h2 class="text-lg font-extrabold" style="color: var(--ink-primary);">
								Guideline Extractor &amp; Quote Co-pilot
							</h2>
						</div>
						<button
							type="button"
							disabled={busyAction !== null}
							onclick={() =>
								runAction(
									'agent1',
									() => api.runOrderExtractQuote(order!.id),
									'Workers selesai menganalisis panduan & mengirim quote ke Notifikasi!'
								)}
							class="btn-ghost text-xs py-1.5 px-3"
						>
							<Play class="h-3.5 w-3.5" />
							{busyAction === 'agent1' ? 'Menganalisis...' : 'Minta Workers Analisis Ulang'}
						</button>
					</div>

					{#if order.extracted_guideline}
						<div class="grid grid-cols-2 sm:grid-cols-4 gap-2.5 text-xs">
							<div class="rounded-xl border p-3" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Margin (T-L-B-R)</p>
								<p class="font-mono font-extrabold text-sm mt-0.5" style="color: var(--ink-primary);">
									{order.extracted_guideline.margin_cm.top}-{order.extracted_guideline.margin_cm.left}-{order.extracted_guideline.margin_cm.bottom}-{order.extracted_guideline.margin_cm.right} cm
								</p>
							</div>
							<div class="rounded-xl border p-3" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Kertas</p>
								<p class="font-mono font-extrabold text-sm mt-0.5" style="color: var(--ink-primary);">
									{order.extracted_guideline.paper_size}
								</p>
							</div>
							<div class="rounded-xl border p-3" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Tipografi</p>
								<p class="font-extrabold text-xs mt-0.5" style="color: var(--ink-primary);">
									{order.extracted_guideline.font_family} {order.extracted_guideline.font_size}pt
								</p>
							</div>
							<div class="rounded-xl border p-3" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Spasi Baris</p>
								<p class="font-mono font-extrabold text-sm mt-0.5" style="color: var(--ink-primary);">
									{order.extracted_guideline.line_spacing}x
								</p>
							</div>
						</div>

						<div class="grid grid-cols-1 sm:grid-cols-2 gap-3 text-xs">
							<div class="rounded-xl border p-3 space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="font-bold uppercase tracking-[0.06em] text-[10px]" style="color: var(--ink-muted);">
									Bagian Romawi (i, ii, iii)
								</p>
								<div class="flex flex-wrap gap-1">
									{#each order.extracted_guideline.roman_sections as sec, idx (`${idx}-${sec}`)}
										<span class="rounded px-2 py-0.5 font-semibold" style="background-color: var(--bg-subtle); color: var(--ink-primary);">
											{sec}
										</span>
									{/each}
								</div>
								<p class="pt-1 text-[11px]" style="color: var(--ink-muted);">
									Angka Arab (1, 2, 3) mulai dari: <strong style="color: var(--ink-primary);">{order.extracted_guideline.arabic_start_chapter}</strong>
								</p>
							</div>

							<div class="rounded-xl border p-3 space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="font-bold uppercase tracking-[0.06em] text-[10px]" style="color: var(--ink-muted);">
									Bab Wajib ({order.extracted_guideline.required_chapters.length})
								</p>
								<ul class="space-y-0.5 list-disc list-inside" style="color: var(--ink-secondary);">
									{#each order.extracted_guideline.required_chapters as ch, idx (`${idx}-${ch}`)}
										<li>{ch}</li>
									{/each}
								</ul>
							</div>
						</div>

						{#if order.extracted_guideline.missing_materials.length > 0}
							<div class="rounded-xl border p-3 text-xs space-y-1" style="background-color: var(--danger-soft); border-color: var(--danger-border); color: var(--danger);">
								<p class="font-bold flex items-center gap-1.5">
									<AlertTriangle class="h-3.5 w-3.5" />
									Bahan Belum Lengkap Terdeteksi:
								</p>
								<ul class="list-disc list-inside space-y-0.5">
									{#each order.extracted_guideline.missing_materials as m, idx (`${idx}-${m}`)}
										<li>{m}</li>
									{/each}
								</ul>
							</div>
						{/if}
					{/if}

					{#if order.quote_estimate}
						<div class="rounded-xl border p-4 space-y-2.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
							<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
								Rincian Estimasi Harga
							</p>
							<div class="divide-y text-xs" style="border-color: var(--border-hairline);">
								{#each order.quote_estimate.breakdown as item, idx (`${idx}-${item.label}`)}
									<div class="py-1.5 flex items-center justify-between gap-2">
										<span style="color: var(--ink-secondary);">{item.label}</span>
										<span class="font-mono font-bold tabular-nums" style="color: var(--ink-primary);">
											{formatIdr(item.amount_idr)}
										</span>
									</div>
								{/each}
								<div class="pt-2 flex items-center justify-between gap-2 text-sm font-extrabold">
									<span style="color: var(--ink-primary);">Total Estimasi</span>
									<span class="font-mono tabular-nums" style="color: var(--accent-text);">
										{formatIdr(order.quote_estimate.total_price_idr)}
									</span>
								</div>
							</div>
							<p class="text-[11px]" style="color: var(--ink-muted);">{order.quote_estimate.rationale}</p>
						</div>
					{/if}

					{#if order.wa_reply_draft}
						<div class="rounded-xl border border-[#334155] bg-[#0F172A] text-slate-100 p-4 space-y-3">
							<div class="flex flex-wrap items-center justify-between gap-2">
								<span class="flex items-center gap-1.5 text-[11px] font-bold uppercase tracking-[0.08em] text-[#93C5FD]">
									<MessageSquare class="h-3.5 w-3.5" />
									Draft Balasan WA Siap Kirim
								</span>
								<div class="flex items-center gap-2">
									<button type="button" onclick={handleCopyWa} class="rounded-lg border border-[#334155] bg-[#1E293B] px-2.5 py-1 text-xs font-semibold text-white hover:bg-slate-700 cursor-pointer inline-flex items-center gap-1">
										<Copy class="h-3 w-3 text-[#FEF08A]" />
										{copiedWa ? 'Disalin!' : 'Salin Draft'}
									</button>
									<a
										href={toWaLink(order.client_wa, order.wa_reply_draft)}
										target="_blank"
										rel="noopener noreferrer"
										class="btn-cobalt text-xs py-1 px-2.5"
									>
										Buka WhatsApp
										<ExternalLink class="h-3 w-3" />
									</a>
								</div>
							</div>
							<pre class="whitespace-pre-wrap font-sans text-xs leading-relaxed text-slate-200">{order.wa_reply_draft}</pre>
						</div>
					{/if}
				</section>

				<!-- PANEL 2: Workers — Penyusun & .docx Builder -->
				<section class="paper-card p-5 sm:p-6 space-y-4">
					<div class="flex flex-wrap items-center justify-between gap-3">
						<div>
							<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--accent-text);">
								Tahap 2 · Workers (Penyusun &amp; .docx Builder)
							</p>
							<h2 class="text-lg font-extrabold" style="color: var(--ink-primary);">
								Outline &amp; Programmatic .docx Builder
							</h2>
						</div>
						<div class="flex flex-wrap items-center gap-2">
							<button
								type="button"
								disabled={busyAction !== null}
								onclick={() =>
									runAction(
										'outline',
										() => api.runOrderGenerateOutline(order!.id),
										'Outline dari Workers sudah siap & menunggu ACC kamu!'
									)}
								class="btn-ghost text-xs py-1.5 px-3"
							>
								<Sparkles class="h-3.5 w-3.5" />
								{busyAction === 'outline' ? 'Menyusun...' : 'Tahap 1: Minta Outline'}
							</button>
							<button
								type="button"
								disabled={busyAction !== null || !canBuildDocx}
								onclick={() =>
									runAction(
										'docx',
										() => api.runOrderBuildDocx(order!.id),
										'Workers selesai menyusun draft & merakit file .docx!'
									)}
								class="btn-cobalt text-xs py-1.5 px-3"
							>
								<FileText class="h-3.5 w-3.5" />
								{busyAction === 'docx' ? 'Merakit .docx...' : 'Tahap 2: Rakit .docx'}
							</button>
						</div>
					</div>

					{#if !canBuildDocx}
						<div class="rounded-xl border p-3.5 flex items-start gap-2.5 text-xs bg-[#FEF08A]/20 border-[#FDE047] dark:bg-[#FEF08A]/10 dark:border-[#FEF08A]/30" style="color: var(--ink-primary);">
							<Lock class="h-4 w-4 shrink-0 mt-0.5" />
							<p>
								<strong>Gerbang Outline Terkunci:</strong> Minta outline dari Workers dulu, lalu klik <strong>ACC</strong> di Notifikasi kanan atas (atau banner atas) sebelum Workers boleh merakit file <code>.docx</code>.
							</p>
						</div>
					{/if}

					{#if order.outline && order.outline.length > 0}
						<div class="space-y-2.5">
							<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
								Struktur Outline ({order.outline.length} Bagian/BAB)
							</p>
							<div class="space-y-2">
								{#each order.outline as ch (`${ch.number}-${ch.title}`)}
									<div class="rounded-xl border p-3.5 space-y-2" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
										<div class="flex flex-wrap items-center justify-between gap-2">
											<h3 class="text-sm font-extrabold" style="color: var(--ink-primary);">
												{ch.title}
											</h3>
											<span class="rounded-full px-2 py-0.5 text-[10px] font-mono font-bold uppercase" style="background-color: var(--bg-subtle); color: var(--ink-secondary);">
												{ch.numbering_type === 'roman' ? 'Romawi (i, ii, iii)' : 'Arab (1, 2, 3)'}
											</span>
										</div>
										<div class="space-y-1.5 pl-2">
											{#each ch.subsections as sub, sIdx (`${sIdx}-${sub.title}`)}
												<div class="text-xs">
													<p class="font-bold" style="color: var(--ink-secondary);">{sub.title}</p>
													<ul class="list-disc list-inside text-[11px] mt-0.5 space-y-0.5" style="color: var(--ink-muted);">
														{#each sub.bullet_points as b, bIdx (`${bIdx}-${b}`)}
															<li>{b}</li>
														{/each}
													</ul>
													{#if sub.needs_confirmation_items.length > 0}
														<div class="flex flex-wrap gap-1 mt-1">
															{#each sub.needs_confirmation_items as item, iIdx (`${iIdx}-${item}`)}
																<span class="rounded px-1.5 py-0.5 text-[10px] font-bold bg-[#FEF08A] text-[#0F172A]">
																	[PERLU KONFIRMASI: {item}]
																</span>
															{/each}
														</div>
													{/if}
												</div>
											{/each}
										</div>
									</div>
								{/each}
							</div>
						</div>
					{/if}

					{#if order.generated_docx_filename}
						<div class="rounded-2xl border p-4 flex flex-col sm:flex-row sm:items-center justify-between gap-3" style="border-color: var(--accent-soft-border); background-color: var(--accent-soft);">
							<div class="space-y-0.5">
								<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--accent-text);">
									File Word Asli Siap Download
								</p>
								<p class="font-mono text-sm font-extrabold" style="color: var(--ink-primary);">
									{order.generated_docx_filename}
								</p>
								<p class="text-xs" style="color: var(--ink-muted);">
									{formatBytes(order.generated_docx_size_bytes ?? 0)} · Heading 1/2 + TOC Otomatis + Section Break Romawi/Arab
								</p>
							</div>
							<button type="button" onclick={handleDownloadDocx} disabled={busyAction === 'download'} class="btn-cobalt shrink-0">
								<Download class="h-4 w-4" />
								{busyAction === 'download' ? 'Mengunduh...' : 'Download .docx'}
							</button>
						</div>
					{/if}

					{#if order.draft_sections && order.draft_sections.length > 0}
						<div class="space-y-2">
							<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
								Preview Isi Draft (Tanda Stabilo = Data Perlu Konfirmasi Klien)
							</p>
							<div class="rounded-xl border p-4 max-h-96 overflow-y-auto space-y-4 text-xs leading-relaxed" style="border-color: var(--border-hairline); background-color: var(--bg-surface);">
								{#each order.draft_sections as sec (`draft-${sec.number}-${sec.title}`)}
									<div class="space-y-2">
										<h3 class="text-sm font-extrabold border-b pb-1" style="color: var(--ink-primary); border-color: var(--border-hairline);">
											{sec.title}
										</h3>
										{#each sec.subsections as sub, subIdx (`draft-sub-${subIdx}-${sub.title}`)}
											<div class="space-y-1">
												<h4 class="font-bold" style="color: var(--ink-secondary);">{sub.title}</h4>
												{#each sub.paragraphs as p, idx (`p-${idx}`)}
													<p style="color: var(--ink-primary);">
														{#each splitMarkers(p) as seg, sIdx (`s-${sIdx}`)}
															{#if seg.highlight}
																<mark class="rounded bg-[#FEF08A] text-[#0F172A] px-1 py-0.5 font-bold">{seg.text}</mark>
															{:else}
																{seg.text}
															{/if}
														{/each}
													</p>
												{/each}
											</div>
										{/each}
									</div>
								{/each}
							</div>
						</div>
					{/if}
				</section>

				<!-- PANEL 3: Workers — QA & Proofreader -->
				<section class="paper-card p-5 sm:p-6 space-y-4">
					<div class="flex flex-wrap items-center justify-between gap-3">
						<div>
							<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--accent-text);">
								Tahap 3 · Workers (QA &amp; Proofreader)
							</p>
							<h2 class="text-lg font-extrabold" style="color: var(--ink-primary);">
								QA Reviewer &amp; Checklist Manager
							</h2>
						</div>
						<button
							type="button"
							disabled={busyAction !== null || !order.draft_sections}
							onclick={() =>
								runAction(
									'qa',
									() => api.runOrderQa(order!.id),
									'Laporan audit QA dari Workers sudah dikirim ke Notifikasi!'
								)}
							class="btn-cobalt text-xs py-1.5 px-3"
						>
							<FileCheck2 class="h-3.5 w-3.5" />
							{busyAction === 'qa' ? 'Mengaudit...' : 'Minta Audit QA'}
						</button>
					</div>

					{#if order.qa_report}
						<div class="flex flex-col sm:flex-row sm:items-center gap-4 rounded-xl border p-4" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
							<div class="rounded-2xl bg-[#0F172A] text-white px-5 py-3 text-center shrink-0">
								<p class="text-[10px] font-bold uppercase tracking-[0.08em] text-[#93C5FD]">Skor QA</p>
								<p class="text-3xl font-extrabold tabular-nums text-[#FEF08A]">{order.qa_report.score}</p>
							</div>
							<div class="space-y-1 text-xs">
								<p class="font-extrabold text-sm" style="color: var(--ink-primary);">
									{order.qa_report.passed ? 'Lolos Standar QA Awal' : 'Perlu Perhatian Eksekutif Sebelum Kirim'}
								</p>
								<p style="color: var(--ink-secondary);">{order.qa_report.summary}</p>
							</div>
						</div>

						<!-- Checklist -->
						<div class="space-y-1.5">
							{#each order.qa_report.checklist as item, idx (`chk-${idx}-${item.label}`)}
								<div class="rounded-xl border px-3.5 py-2.5 flex items-start gap-2.5 text-xs" style="border-color: var(--border-hairline); background-color: var(--bg-surface);">
									{#if item.passed}
										<CheckCircle2 class="h-4 w-4 shrink-0 mt-0.5 text-emerald-600 dark:text-emerald-400" />
									{:else}
										<AlertTriangle class="h-4 w-4 shrink-0 mt-0.5 text-amber-500" />
									{/if}
									<div>
										<p class="font-bold" style="color: var(--ink-primary);">{item.label}</p>
										<p style="color: var(--ink-muted);">{item.detail}</p>
									</div>
								</div>
							{/each}
						</div>

						<div class="grid grid-cols-1 sm:grid-cols-2 gap-3 text-xs">
							<div class="rounded-xl border p-3 space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="font-bold uppercase text-[10px] tracking-[0.06em]" style="color: var(--ink-muted);">
									Typo &amp; Kata Terlarang ({order.qa_report.typos.length})
								</p>
								{#if order.qa_report.typos.length === 0}
									<p style="color: var(--success);">Bersih, tidak ada typo kritis.</p>
								{:else}
									{#each order.qa_report.typos as t, idx (`typo-${idx}-${t.location}`)}
										<p style="color: var(--ink-secondary);">
											<strong style="color: var(--ink-primary);">{t.location}:</strong> {t.issue} — {t.suggestion}
										</p>
									{/each}
								{/if}
							</div>

							<div class="rounded-xl border p-3 space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="font-bold uppercase text-[10px] tracking-[0.06em]" style="color: var(--ink-muted);">
									Konsistensi Istilah ({order.qa_report.term_consistency.length})
								</p>
								{#if order.qa_report.term_consistency.length === 0}
									<p style="color: var(--success);">Istilah &amp; gaya bahasa konsisten.</p>
								{:else}
									{#each order.qa_report.term_consistency as tc, idx (`tc-${idx}-${tc.location}`)}
										<p style="color: var(--ink-secondary);">
											<strong style="color: var(--ink-primary);">{tc.location}:</strong> {tc.issue} — {tc.suggestion}
										</p>
									{/each}
								{/if}
							</div>

							<div class="rounded-xl border p-3 space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="font-bold uppercase text-[10px] tracking-[0.06em]" style="color: var(--ink-muted);">
									Kelengkapan Bab vs Panduan ({order.qa_report.chapter_completeness.length})
								</p>
								{#if order.qa_report.chapter_completeness.length === 0}
									<p style="color: var(--ink-muted);">Belum ada daftar bab wajib.</p>
								{:else}
									<div class="space-y-1">
										{#each order.qa_report.chapter_completeness as ch, idx (`cc-${idx}-${ch.required_chapter}`)}
											<div class="flex items-start gap-1.5">
												{#if ch.present}
													<CheckCircle2 class="h-3.5 w-3.5 shrink-0 mt-0.5 text-emerald-600 dark:text-emerald-400" />
												{:else}
													<AlertTriangle class="h-3.5 w-3.5 shrink-0 mt-0.5 text-amber-500" />
												{/if}
												<p style="color: var(--ink-secondary);">
													<strong style="color: var(--ink-primary);">{ch.required_chapter}:</strong> {ch.note}
												</p>
											</div>
										{/each}
									</div>
								{/if}
							</div>

							<div class="rounded-xl border p-3 space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="font-bold uppercase text-[10px] tracking-[0.06em]" style="color: var(--ink-muted);">
									Marker Konfirmasi Tersisa ({order.qa_report.confirmation_markers.length})
								</p>
								{#if order.qa_report.confirmation_markers.length === 0}
									<p style="color: var(--success);">Semua data sudah lengkap.</p>
								{:else}
									{#each order.qa_report.confirmation_markers as cm, idx (`cm-${idx}`)}
										<p style="color: var(--ink-secondary);">
											<mark class="rounded bg-[#FEF08A] text-[#0F172A] px-1 font-bold">{cm.location}</mark> {cm.issue}
										</p>
									{/each}
								{/if}
							</div>
						</div>

						{#if qaPreviewFiles.length > 0}
							<div class="rounded-xl border p-3.5 space-y-2.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="font-bold uppercase text-[10px] tracking-[0.06em]" style="color: var(--ink-muted);">
									Preview Visual Halaman ({qaPreviewFiles.length} hal)
								</p>
								<div class="sidebar-scroll flex gap-3 overflow-x-auto pb-2">
									{#each qaPreviewFiles as pf, idx (pf.id)}
										<a
											href={pf.url}
											target="_blank"
											rel="noopener noreferrer"
											class="shrink-0 rounded-xl border overflow-hidden hover:border-[#2563EB] transition-colors bg-white"
											style="border-color: var(--border-hairline);"
											title={`Buka ${pf.filename}`}
										>
											<img src={pf.url} alt={`Preview halaman ${idx + 1}`} class="h-36 w-auto object-contain block" loading="lazy" />
											<span class="block text-center text-[10px] font-bold py-1" style="color: var(--ink-secondary); background-color: var(--bg-subtle);">
												Hal {idx + 1}
											</span>
										</a>
									{/each}
								</div>
							</div>
						{/if}

						{#if qaMissingItemsWa}
							<div class="rounded-xl border border-[#334155] bg-[#0F172A] text-slate-100 p-4 space-y-2.5">
								<div class="flex flex-wrap items-center justify-between gap-2">
									<p class="text-[11px] font-bold uppercase tracking-[0.06em] text-[#FEF08A]">
										Checklist Konfirmasi Klien (WA)
									</p>
									<div class="flex items-center gap-2">
										<button type="button" onclick={handleCopyMissingWa} class="btn-ghost text-[11px] py-1 px-2.5 bg-slate-800 border-slate-700 text-slate-100 hover:bg-slate-700">
											<Copy class="h-3 w-3" />
											{copiedMissingWa ? 'Tersalin!' : 'Copy Checklist WA'}
										</button>
										<a
											href={toWaLink(order.client_wa, qaMissingItemsWa)}
											target="_blank"
											rel="noopener noreferrer"
											class="btn-cobalt text-[11px] py-1 px-2.5"
										>
											<MessageSquare class="h-3 w-3" />
											Kirim WA
										</a>
									</div>
								</div>
								<pre class="whitespace-pre-wrap font-sans text-xs leading-relaxed text-slate-200">{qaMissingItemsWa}</pre>
							</div>
						{/if}
					{:else}
						<p class="text-xs" style="color: var(--ink-muted);">
							Build file <code>.docx</code> terlebih dahulu untuk menjalankan audit QA otomatis.
						</p>
					{/if}
				</section>

				<!-- PANEL 4: Completion & Handoff to Researcher -->
				<section class="paper-card p-5 sm:p-6 space-y-4">
					<div>
						<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--accent-text);">
							Serah Terima ke Researcher
						</p>
						<h2 class="text-lg font-extrabold" style="color: var(--ink-primary);">
							Order ACC → Setor ke Researcher (Anonim)
						</h2>
						<p class="text-xs mt-1" style="color: var(--ink-muted);">
							Setelah klien ACC, semua data pribadi (nama, WA, email, NIM/NIS, sekolah/kampus, instansi) otomatis dihapus sebelum dikirim ke meja <strong>Researcher</strong> sebagai studi kasus anonim.
						</p>
					</div>

					<div class="flex flex-wrap items-center gap-3">
						{#if order.status === 'ready_to_send'}
							<button
								type="button"
								disabled={busyAction !== null}
								onclick={() =>
									runAction(
										'complete',
										() => api.updateOrder(order!.id, { status: 'completed_acc' }),
										'Order ditandai Selesai (ACC)! Siap diserahkan ke Researcher.'
									)}
								class="btn-cobalt"
							>
								<CheckCircle2 class="h-4 w-4" />
								Tandai Selesai (ACC)
							</button>
						{/if}

						{#if order.status === 'completed_acc'}
							{#if order.flywheel_idea_id}
								<a href="/research" class="btn-cobalt">
									<ShieldCheck class="h-4 w-4" />
									Sudah Terkirim · Lihat Meja Researcher
								</a>
							{:else}
								<button
									type="button"
									disabled={busyAction !== null}
									onclick={handleFlywheel}
									class="btn-cobalt"
								>
									<ShieldAlert class="h-4 w-4" />
									{busyAction === 'flywheel' ? 'Membersihkan data pribadi...' : 'Kirim ke Researcher (Studi Kasus Anonim)'}
								</button>
							{/if}
						{:else if order.status !== 'ready_to_send'}
							<p class="text-xs rounded-lg border px-3 py-2" style="border-color: var(--border-hairline); color: var(--ink-muted);">
								Selesaikan audit QA &amp; tandai <strong>Selesai (ACC)</strong> untuk meneruskan kasus anonim ke Researcher.
							</p>
						{/if}
					</div>
				</section>
			</div>

			<!-- Right Sidebar: Raw Inputs, Files, Activity Timeline -->
			<aside class="lg:col-span-4 space-y-5">
				<div class="paper-card p-5 space-y-3">
					<h3 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
						File Klien ({clientFiles.length})
					</h3>
					{#if clientFiles.length === 0}
						<p class="text-xs" style="color: var(--ink-muted);">Tidak ada lampiran file.</p>
					{:else}
						<div class="space-y-2">
							{#each clientFiles as f (f.id)}
								<a
									href={f.url}
									target="_blank"
									rel="noopener noreferrer"
									class="block rounded-xl border p-2.5 hover:border-[#2563EB] transition-colors text-xs"
									style="border-color: var(--border-hairline); background-color: var(--bg-elevated);"
								>
									<div class="flex items-center justify-between gap-2">
										<span class="font-bold truncate" style="color: var(--ink-primary);">{f.filename}</span>
										<span class="uppercase font-mono text-[10px] shrink-0" style="color: var(--accent-text);">{f.file_kind}</span>
									</div>
									<p class="text-[11px] mt-0.5" style="color: var(--ink-muted);">{formatBytes(f.size_bytes)}</p>
								</a>
							{/each}
						</div>
					{/if}
				</div>

				<div class="paper-card p-5 space-y-3">
					<h3 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
						Catatan Mentah / Logbook
					</h3>
					<p class="text-xs whitespace-pre-wrap leading-relaxed max-h-60 overflow-y-auto" style="color: var(--ink-secondary);">
						{order.raw_notes || 'Belum ada catatan mentah.'}
					</p>
				</div>

				<div class="paper-card p-5 space-y-3">
					<h3 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
						Aktivitas ({order.activities.length})
					</h3>
					<div class="space-y-2.5 max-h-72 overflow-y-auto pr-1">
						{#each order.activities as act (act.id)}
							<div class="text-xs border-l-2 pl-2.5 space-y-0.5" style="border-color: var(--accent-soft-border);">
								<p class="font-bold" style="color: var(--ink-primary);">{act.action}</p>
								<p class="text-[11px]" style="color: var(--ink-muted);">
									{act.actor_label} · {formatRelativeTime(act.created_at)}
								</p>
							</div>
						{/each}
					</div>
				</div>
			</aside>
		</div>
	{/if}
</div>

{#if showDeleteConfirm && order}
	<div class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-[#0F172A]/60 backdrop-blur-xs">
		<div class="paper-card w-full max-w-md p-6 space-y-4" role="dialog" aria-modal="true">
			<h2 class="text-base font-extrabold" style="color: var(--ink-primary);">Hapus Order {order.order_code}?</h2>
			<p class="text-sm" style="color: var(--ink-muted);">
				Seluruh file lampiran dan hasil <code>.docx</code> akan ikut terhapus permanen.
			</p>
			<div class="flex justify-end gap-2">
				<button type="button" onclick={() => (showDeleteConfirm = false)} class="btn-ghost">Batal</button>
				<button type="button" onclick={handleDelete} disabled={busyAction === 'delete'} class="btn-danger">
					{busyAction === 'delete' ? 'Menghapus...' : 'Ya, Hapus Order'}
				</button>
			</div>
		</div>
	</div>
{/if}
