<script lang="ts">
	import { onMount } from 'svelte';
	import { api } from '#lib/api.ts';
	import {
		copyToClipboard,
		formatIdr,
		formatShortDate,
		fromLocalDatetimeInputValue,
		ORDER_FILE_LIMITS,
		ORDER_STATUS_META
	} from '#lib/format.ts';
	import type {
		PackageType,
		PublicOrderCreateResponse,
		PublicOrderStatusResponse,
		PublicPricingResponse,
		ReportType
	} from '#lib/types.ts';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import DiformatLogo from '#lib/components/DiformatLogo.svelte';
	import { theme } from '#lib/stores/theme.svelte.ts';
	import {
		CheckCircle2,
		Copy,
		FileScan,
		FileText,
		Image as ImageIcon,
		Search,
		Send,
		ShieldCheck,
		Sparkles,
		Sun,
		Moon,
		Upload,
		BookOpen,
		Phone,
		X
	} from 'lucide-svelte';

	let activeTab = $state<'form' | 'status'>('form');

	// Form state
	let clientName = $state('');
	let clientWa = $state('');
	let major = $state('');
	let institutionName = $state('');
	let reportType = $state<ReportType>('pkl');
	let packageType = $state<PackageType>('paket_lengkap');
	let deadlineLocal = $state(defaultDeadlineValue());
	let rawNotes = $state('');
	let guidelineText = $state('');

	let publicPricing = $state<PublicPricingResponse>({
		paket_rapi_base_idr: 45000,
		paket_lengkap_base_idr: 120000,
		base_pages_included: 20,
		extra_page_step: 10,
		extra_page_fee_idr: 15000,
		base_chapters_included: 5,
		extra_chapter_fee_idr: 10000,
		express_max_hours: 24,
		express_multiplier: 0.5,
		priority_max_hours: 72,
		priority_multiplier: 0.25
	});

	let rawDocxFiles = $state<File[]>([]);
	let guidelineFiles = $state<File[]>([]);
	let scannedDocFiles = $state<File[]>([]);
	let photoFiles = $state<File[]>([]);

	let submitting = $state(false);
	let createdOrder = $state<PublicOrderCreateResponse | null>(null);

	// Lookup state
	let lookupCode = $state('');
	let lookupPhone = $state('');
	let lookingUp = $state(false);
	let lookupResult = $state<PublicOrderStatusResponse | null>(null);
	let lookupError = $state('');

	function formatStartingBadge(idr: number): string {
		if (idr >= 1000 && idr % 1000 === 0) {
			return `Rp ${Math.round(idr / 1000)}rb+`;
		}
		return `${formatIdr(idr)}+`;
	}

	onMount(async () => {
		try {
			publicPricing = await api.publicOrderPricing();
		} catch {
			// Silent fallback to default starting prices
		}
	});

	function defaultDeadlineValue(): string {
		const dt = new Date(Date.now() + 4 * 24 * 60 * 60 * 1000);
		const pad = (n: number) => String(n).padStart(2, '0');
		return `${dt.getFullYear()}-${pad(dt.getMonth() + 1)}-${pad(dt.getDate())}T${pad(dt.getHours())}:00`;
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
			toast.error(`Maksimal ${limit} file untuk ${label}. (${dropped} file tidak ditambahkan)`);
		}
		return next;
	}

	function handleDocxChange(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		rawDocxFiles = appendLimitedFiles(
			rawDocxFiles,
			input.files,
			ORDER_FILE_LIMITS.raw_docx,
			'Dokumen Mentah'
		);
		input.value = '';
	}

	function handleGuidelineChange(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		guidelineFiles = appendLimitedFiles(
			guidelineFiles,
			input.files,
			ORDER_FILE_LIMITS.guideline,
			'Buku Panduan Format'
		);
		input.value = '';
	}

	function handleScannedDocsChange(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		scannedDocFiles = appendLimitedFiles(
			scannedDocFiles,
			input.files,
			ORDER_FILE_LIMITS.scanned_doc,
			'Scan Dokumen'
		);
		input.value = '';
	}

	function handlePhotosChange(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		photoFiles = appendLimitedFiles(
			photoFiles,
			input.files,
			ORDER_FILE_LIMITS.photo,
			'Foto Dokumentasi'
		);
		input.value = '';
	}

	async function handleSubmit(e: SubmitEvent) {
		e.preventDefault();
		if (!clientName.trim() || !clientWa.trim()) {
			toast.error('Nama dan nomor WhatsApp wajib diisi ya.');
			return;
		}
		if (!major.trim() || !institutionName.trim()) {
			toast.error('Jurusan/Program Studi dan Nama Instansi/Kampus/Sekolah wajib diisi ya.');
			return;
		}
		const deadlineIso = fromLocalDatetimeInputValue(deadlineLocal);
		if (!deadlineIso) {
			toast.error('Pilih tanggal & jam target deadline yang valid.');
			return;
		}

		submitting = true;
		try {
			const fd = new FormData();
			fd.set('client_name', clientName.trim());
			fd.set('client_wa', clientWa.trim());
			fd.set('major', major.trim());
			fd.set('institution_name', institutionName.trim());
			fd.set('report_type', reportType);
			fd.set('package_type', packageType);
			fd.set('deadline_at', deadlineIso);
			fd.set('raw_notes', rawNotes.trim());
			fd.set('guideline_text', guidelineText.trim());
			for (const doc of rawDocxFiles) {
				fd.append('raw_docx', doc);
			}
			for (const guide of guidelineFiles) {
				fd.append('guideline', guide);
			}
			for (const scan of scannedDocFiles) {
				fd.append('scanned_doc', scan);
			}
			for (const photo of photoFiles) {
				fd.append('photos', photo);
			}

			const res = await api.publicCreateOrder(fd);
			createdOrder = res;
			lookupCode = res.order_code;
			lookupPhone = clientWa.trim();
			toast.success(`Order ${res.order_code} berhasil dikirim!`);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal mengirim order.');
		} finally {
			submitting = false;
		}
	}

	async function handleLookup(e: SubmitEvent) {
		e.preventDefault();
		if (!lookupCode.trim() || !lookupPhone.trim()) {
			lookupError = 'Masukkan kode order (DF-...) dan nomor WhatsApp yang dipakai saat order.';
			return;
		}
		lookingUp = true;
		lookupError = '';
		lookupResult = null;
		try {
			lookupResult = await api.publicOrderStatus(lookupCode.trim(), lookupPhone.trim());
		} catch (err) {
			lookupError =
				err instanceof Error ? err.message : 'Order tidak ditemukan atau nomor telepon tidak cocok.';
		} finally {
			lookingUp = false;
		}
	}

	async function copyOrderCode(code: string) {
		if (await copyToClipboard(code)) {
			toast.success(`Kode ${code} disalin`);
		}
	}

	function resetForm() {
		createdOrder = null;
		clientName = '';
		clientWa = '';
		major = '';
		institutionName = '';
		rawNotes = '';
		guidelineText = '';
		rawDocxFiles = [];
		guidelineFiles = [];
		scannedDocFiles = [];
		photoFiles = [];
		deadlineLocal = defaultDeadlineValue();
	}

	const pipelineSteps = [
		'intake_pending',
		'quoted',
		'outline_approval',
		'drafting',
		'qa_review',
		'ready_to_send',
		'completed_acc'
	];
</script>

<svelte:head>
	<title>Order Form — diformat.id</title>
</svelte:head>

<div class="min-h-screen flex flex-col" style="background-color: var(--bg-canvas);">
	<!-- Public Minimal Header -->
	<header
		class="sticky top-0 z-20 border-b backdrop-blur-md"
		style="background-color: color-mix(in srgb, var(--bg-canvas) 92%, transparent); border-color: var(--border-hairline);"
	>
		<div class="mx-auto max-w-4xl px-4 sm:px-6 h-16 flex items-center justify-between gap-3">
			<a href="/order" class="shrink-0">
				<DiformatLogo variant="full" size="md" />
			</a>
			<div class="flex items-center gap-2">
				<button
					type="button"
					onclick={() => theme.toggle()}
					class="btn-ghost p-2"
					aria-label="Ganti tema"
				>
					{#if theme.mode === 'dark'}
						<Sun class="h-4 w-4 text-[#93C5FD]" />
					{:else}
						<Moon class="h-4 w-4" />
					{/if}
				</button>
				<a href="/login" class="btn-ghost text-xs py-1.5 px-3">
					Admin
				</a>
			</div>
		</div>
	</header>

	<main class="flex-1 mx-auto w-full max-w-4xl px-4 sm:px-6 py-8 sm:py-10 space-y-6">
		<!-- Hero -->
		<div class="space-y-3 text-center sm:text-left">
			<span class="pill-label pill-cobalt">
				<Sparkles class="h-3.5 w-3.5" />
				Bantuan Formatin &amp; Rapihin Laporan · Tanpa Ribet
			</span>
			<h1 class="text-3xl sm:text-4xl font-extrabold tracking-[-0.03em] leading-[1.12]" style="color: var(--ink-primary);">
				Kirim bahan laporanmu, biar kita <span class="stabilo-mark">rapihin sampai ACC.</span>
			</h1>
			<p class="text-sm sm:text-base max-w-2xl leading-relaxed" style="color: var(--ink-muted);">
				Upload catatan/logbook, file Word mentah (opsional), foto kegiatan, dan buku panduan kampus/sekolahmu. Estimasi awal muncul instan &amp; tim kita langsung follow-up via WhatsApp.
			</p>
		</div>

		<!-- Tabs -->
		<div class="inline-flex rounded-full p-1 border" style="background-color: var(--bg-surface); border-color: var(--border-hairline);">
			<button
				type="button"
				onclick={() => (activeTab = 'form')}
				class="segmented-pill {activeTab === 'form' ? 'segmented-pill-active' : ''}"
			>
				<Send class="h-3.5 w-3.5" />
				Buat Order Baru
			</button>
			<button
				type="button"
				onclick={() => (activeTab = 'status')}
				class="segmented-pill {activeTab === 'status' ? 'segmented-pill-active' : ''}"
			>
				<Search class="h-3.5 w-3.5" />
				Cek Status Order
			</button>
		</div>

		{#if activeTab === 'form'}
			{#if createdOrder}
				<div class="paper-card p-6 sm:p-8 space-y-5">
					<div class="flex items-start gap-3">
						<div class="rounded-2xl p-2.5" style="background-color: var(--success-soft); color: var(--success);">
							<CheckCircle2 class="h-6 w-6" />
						</div>
						<div class="space-y-1">
							<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--success);">
								Order Diterima
							</p>
							<h2 class="text-xl font-extrabold" style="color: var(--ink-primary);">
								Siap! Tim diformat.id sedang mengecek panduanmu.
							</h2>
							<p class="text-sm" style="color: var(--ink-muted);">{createdOrder.message}</p>
						</div>
					</div>

					<div class="rounded-2xl bg-[#0F172A] text-white p-5 flex flex-col sm:flex-row sm:items-center justify-between gap-4 border border-[#334155]">
						<div>
							<p class="text-[11px] font-bold uppercase tracking-[0.08em] text-[#93C5FD]">
								Kode Tracking Order
							</p>
							<p class="font-mono text-2xl font-extrabold text-[#FEF08A] mt-0.5 tracking-wide">
								{createdOrder.order_code}
							</p>
						</div>
						<button type="button" onclick={() => copyOrderCode(createdOrder!.order_code)} class="btn-cobalt shrink-0">
							<Copy class="h-4 w-4" />
							Salin Kode
						</button>
					</div>

					<div class="grid grid-cols-1 sm:grid-cols-3 gap-3 text-sm">
						<div class="rounded-xl border p-3.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
							<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">Jenis &amp; Paket</p>
							<p class="font-bold mt-1 uppercase" style="color: var(--ink-primary);">
								{createdOrder.report_type} · {createdOrder.package_type === 'paket_lengkap' ? 'Paket Lengkap' : 'Paket Rapi'}
							</p>
						</div>
						<div class="rounded-xl border p-3.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
							<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">Estimasi Awal</p>
							<p class="font-bold mt-1 tabular-nums" style="color: var(--accent-text);">
								{formatIdr(createdOrder.estimated_total_idr)}
							</p>
						</div>
						<div class="rounded-xl border p-3.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
							<p class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">Target Deadline</p>
							<p class="font-bold mt-1" style="color: var(--ink-primary);">
								{formatShortDate(createdOrder.deadline_at)}
							</p>
						</div>
					</div>

					<div class="flex flex-wrap gap-2.5 pt-2">
						<button
							type="button"
							onclick={() => {
								activeTab = 'status';
								lookupCode = createdOrder!.order_code;
							}}
							class="btn-cobalt"
						>
							<Search class="h-4 w-4" />
							Cek Status Order
						</button>
						<button type="button" onclick={resetForm} class="btn-ghost">
							Kirim Order Lainnya
						</button>
					</div>
				</div>
			{:else}
				<form onsubmit={handleSubmit} class="paper-card p-5 sm:p-8 space-y-6">
					<!-- Identitas Klien -->
					<div class="space-y-3">
						<h2 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
							1. Data Kontak &amp; Jadwal
						</h2>
						<div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
							<div>
								<label for="order-name" class="block text-xs font-bold mb-1.5" style="color: var(--ink-secondary);">
									Nama Lengkap / Panggilan *
								</label>
								<input id="order-name" type="text" class="archival-input" placeholder="Mis. Budi Santoso" bind:value={clientName} required />
							</div>
							<div>
								<label for="order-wa" class="block text-xs font-bold mb-1.5" style="color: var(--ink-secondary);">
									Nomor WhatsApp Aktif *
								</label>
								<input id="order-wa" type="tel" class="archival-input" placeholder="Mis. 081234567890" bind:value={clientWa} required />
							</div>
						</div>

						<div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
							<div>
								<label for="order-major" class="block text-xs font-bold mb-1.5" style="color: var(--ink-secondary);">
									Jurusan / Program Studi *
								</label>
								<input id="order-major" type="text" class="archival-input" placeholder="Mis. Teknik Informatika / Akuntansi / TKJ" bind:value={major} required />
							</div>
							<div>
								<label for="order-institution" class="block text-xs font-bold mb-1.5" style="color: var(--ink-secondary);">
									Nama Instansi / Kampus / Sekolah *
								</label>
								<input id="order-institution" type="text" class="archival-input" placeholder="Mis. Universitas Brawijaya / SMK N 1 Bandung / PT Telkom" bind:value={institutionName} required />
							</div>
						</div>

						<div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
							<div>
								<label for="order-type" class="block text-xs font-bold mb-1.5" style="color: var(--ink-secondary);">
									Jenis Laporan *
								</label>
								<select id="order-type" class="archival-input" bind:value={reportType}>
									<option value="pkl">PKL / Prakerin</option>
									<option value="kkn">KKN / Pengabdian</option>
									<option value="lpj">LPJ Kegiatan / Organisasi</option>
									<option value="lainnya">Lainnya</option>
								</select>
							</div>
							<div>
								<label for="order-deadline" class="block text-xs font-bold mb-1.5" style="color: var(--ink-secondary);">
									Target Deadline *
								</label>
								<input id="order-deadline" type="datetime-local" class="archival-input" bind:value={deadlineLocal} required />
							</div>
						</div>
					</div>

					<!-- Paket -->
					<div class="space-y-2.5">
						<h2 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
							2. Pilih Paket Pengerjaan
						</h2>
						<div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
							<button
								type="button"
								onclick={() => (packageType = 'paket_rapi')}
								class="text-left rounded-2xl border p-4 cursor-pointer transition-all"
								style={packageType === 'paket_rapi'
									? 'border-color: var(--accent); background-color: var(--accent-soft); box-shadow: 0 0 0 1px var(--accent);'
									: 'border-color: var(--border-hairline); background-color: var(--bg-elevated);'}
							>
								<div class="flex items-center justify-between gap-2">
									<span class="font-extrabold text-sm" style="color: var(--ink-primary);">Paket Rapi</span>
									<span class="pill-label pill-cobalt">{formatStartingBadge(publicPricing.paket_rapi_base_idr)}</span>
								</div>
								<p class="text-xs mt-1.5 leading-relaxed" style="color: var(--ink-muted);">
									Naskah sudah ada. Kita bantu formatin margin, font, Heading, Daftar Isi otomatis, &amp; nomor halaman Romawi/Angka.
								</p>
							</button>

							<button
								type="button"
								onclick={() => (packageType = 'paket_lengkap')}
								class="text-left rounded-2xl border p-4 cursor-pointer transition-all"
								style={packageType === 'paket_lengkap'
									? 'border-color: var(--accent); background-color: var(--accent-soft); box-shadow: 0 0 0 1px var(--accent);'
									: 'border-color: var(--border-hairline); background-color: var(--bg-elevated);'}
							>
								<div class="flex items-center justify-between gap-2">
									<span class="font-extrabold text-sm" style="color: var(--ink-primary);">Paket Lengkap</span>
									<span class="rounded-full bg-[#FEF08A] text-[#0F172A] px-2.5 py-0.5 text-[10px] font-bold uppercase tracking-[0.06em]">{formatStartingBadge(publicPricing.paket_lengkap_base_idr)}</span>
								</div>
								<p class="text-xs mt-1.5 leading-relaxed" style="color: var(--ink-muted);">
									Punya catatan mentah/logbook aja? Kita bantu susun struktur laporan dari datamu (tanpa mengarang fakta) + format Word rapi.
								</p>
							</button>
						</div>
					</div>

					<!-- Bahan & Panduan -->
					<div class="space-y-4">
						<h2 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
							3. Catatan Mentah &amp; Panduan Format
						</h2>
						<div>
							<label for="order-notes" class="block text-xs font-bold mb-1.5" style="color: var(--ink-secondary);">
								Catatan Mentah / Logbook / Daftar Kegiatan
							</label>
							<textarea
								id="order-notes"
								rows="5"
								class="archival-input"
								placeholder="Tempel catatan harian, logbook, tempat kegiatan, atau instruksi khusus di sini. Tenang, fakta kegiatanmu tidak akan dikarang."
								bind:value={rawNotes}
							></textarea>
						</div>

						<div>
							<label for="order-guideline-text" class="block text-xs font-bold mb-1.5" style="color: var(--ink-secondary);">
								Aturan Buku Panduan Kampus/Sekolah (teks opsional)
							</label>
							<textarea
								id="order-guideline-text"
								rows="3"
								class="archival-input"
								placeholder="Contoh: A4, margin atas 4 kiri 4 bawah 3 kanan 3, Times New Roman 12pt spasi 1.5, romawi i-iii, bab 1 mulai angka 1."
								bind:value={guidelineText}
							></textarea>
						</div>

						<div class="space-y-3">
							<!-- Domain 1: Dokumen Mentah (max 3) -->
							<div class="rounded-xl border p-3.5 space-y-2" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<div class="flex flex-wrap items-center justify-between gap-2">
									<div class="flex items-center gap-2 text-xs font-bold" style="color: var(--ink-primary);">
										<span class="h-6 w-6 rounded-lg inline-flex items-center justify-center bg-[#2563EB]/12 text-[#2563EB]">
											<FileText class="h-3.5 w-3.5" />
										</span>
										<span>Dokumen Mentah ({rawDocxFiles.length}/{ORDER_FILE_LIMITS.raw_docx})</span>
										<span class="text-[10px] font-semibold px-1.5 py-0.5 rounded" style="background-color: var(--bg-subtle); color: var(--ink-muted);">
											.docx / .txt / .md
										</span>
									</div>
									<label class="btn-ghost text-[11px] py-1 px-2.5 {rawDocxFiles.length >= ORDER_FILE_LIMITS.raw_docx ? 'opacity-50 pointer-events-none' : 'cursor-pointer'}">
										<Upload class="h-3 w-3" />
										{rawDocxFiles.length >= ORDER_FILE_LIMITS.raw_docx ? 'Maks Tercapai' : 'Pilih File'}
										<input type="file" accept=".docx,.txt,.md" multiple disabled={rawDocxFiles.length >= ORDER_FILE_LIMITS.raw_docx} class="hidden" onchange={handleDocxChange} />
									</label>
								</div>
								{#if rawDocxFiles.length > 0}
									<div class="flex flex-wrap gap-1.5">
										{#each rawDocxFiles as doc, idx (`doc-${doc.name}-${doc.size}-${doc.lastModified}`)}
											<span class="inline-flex items-center gap-1.5 rounded-lg border px-2 py-1 text-[11px] font-semibold max-w-full" style="border-color: var(--border-hairline); background-color: var(--bg-surface); color: var(--ink-primary);">
												<span class="truncate max-w-[180px]">{doc.name}</span>
												<button type="button" onclick={() => (rawDocxFiles = rawDocxFiles.filter((_, i) => i !== idx))} class="hover:opacity-75 cursor-pointer shrink-0" style="color: var(--ink-muted);" aria-label="Hapus {doc.name}">
													<X class="h-3 w-3" />
												</button>
											</span>
										{/each}
									</div>
								{:else}
									<p class="text-[11px]" style="color: var(--ink-muted);">Opsional (maks {ORDER_FILE_LIMITS.raw_docx} file) — draft Word atau file teks laporan yang sudah ada.</p>
								{/if}
							</div>

							<!-- Domain 2: Buku Panduan Format (max 3) -->
							<div class="rounded-xl border p-3.5 space-y-2" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<div class="flex flex-wrap items-center justify-between gap-2">
									<div class="flex items-center gap-2 text-xs font-bold" style="color: var(--ink-primary);">
										<span class="h-6 w-6 rounded-lg inline-flex items-center justify-center bg-amber-500/15 text-amber-700 dark:text-amber-300">
											<BookOpen class="h-3.5 w-3.5" />
										</span>
										<span>Buku Panduan Format ({guidelineFiles.length}/{ORDER_FILE_LIMITS.guideline})</span>
										<span class="text-[10px] font-semibold px-1.5 py-0.5 rounded" style="background-color: var(--bg-subtle); color: var(--ink-muted);">
											.pdf / .docx / .txt / gambar
										</span>
									</div>
									<label class="btn-ghost text-[11px] py-1 px-2.5 {guidelineFiles.length >= ORDER_FILE_LIMITS.guideline ? 'opacity-50 pointer-events-none' : 'cursor-pointer'}">
										<Upload class="h-3 w-3" />
										{guidelineFiles.length >= ORDER_FILE_LIMITS.guideline ? 'Maks Tercapai' : 'Pilih Panduan'}
										<input type="file" accept=".pdf,.docx,.txt,.md,image/png,image/jpeg,image/webp,.png,.jpg,.jpeg,.webp,.jfif" multiple disabled={guidelineFiles.length >= ORDER_FILE_LIMITS.guideline} class="hidden" onchange={handleGuidelineChange} />
									</label>
								</div>
								{#if guidelineFiles.length > 0}
									<div class="flex flex-wrap gap-1.5">
										{#each guidelineFiles as guide, idx (`guide-${guide.name}-${guide.size}-${guide.lastModified}`)}
											<span class="inline-flex items-center gap-1.5 rounded-lg border px-2 py-1 text-[11px] font-semibold max-w-full" style="border-color: var(--border-hairline); background-color: var(--bg-surface); color: var(--ink-primary);">
												<span class="truncate max-w-[180px]">{guide.name}</span>
												<button type="button" onclick={() => (guidelineFiles = guidelineFiles.filter((_, i) => i !== idx))} class="hover:opacity-75 cursor-pointer shrink-0" style="color: var(--ink-muted);" aria-label="Hapus {guide.name}">
													<X class="h-3 w-3" />
												</button>
											</span>
										{/each}
									</div>
								{:else}
									<p class="text-[11px]" style="color: var(--ink-muted);">Opsional (maks {ORDER_FILE_LIMITS.guideline} file) — PDF, Word, atau foto ketentuan margin/font dari kampus/sekolah.</p>
								{/if}
							</div>

							<!-- Domain 3: Scan Dokumen (max 15) -->
							<div class="rounded-xl border p-3.5 space-y-2" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<div class="flex flex-wrap items-center justify-between gap-2">
									<div class="flex items-center gap-2 text-xs font-bold" style="color: var(--ink-primary);">
										<span class="h-6 w-6 rounded-lg inline-flex items-center justify-center bg-sky-500/15 text-sky-700 dark:text-sky-300">
											<FileScan class="h-3.5 w-3.5" />
										</span>
										<span>Scan Dokumen ({scannedDocFiles.length}/{ORDER_FILE_LIMITS.scanned_doc})</span>
										<span class="text-[10px] font-semibold px-1.5 py-0.5 rounded" style="background-color: var(--bg-subtle); color: var(--ink-muted);">
											.pdf / gambar hasil scan
										</span>
									</div>
									<label class="btn-ghost text-[11px] py-1 px-2.5 {scannedDocFiles.length >= ORDER_FILE_LIMITS.scanned_doc ? 'opacity-50 pointer-events-none' : 'cursor-pointer'}">
										<Upload class="h-3 w-3" />
										{scannedDocFiles.length >= ORDER_FILE_LIMITS.scanned_doc ? 'Maks Tercapai' : 'Tambah Scan'}
										<input type="file" accept=".pdf,application/pdf,image/png,image/jpeg,image/webp,image/gif,image/bmp,image/avif,.png,.jpg,.jpeg,.webp,.jfif,.gif,.bmp,.avif" multiple disabled={scannedDocFiles.length >= ORDER_FILE_LIMITS.scanned_doc} class="hidden" onchange={handleScannedDocsChange} />
									</label>
								</div>
								{#if scannedDocFiles.length > 0}
									<div class="flex flex-wrap gap-1.5">
										{#each scannedDocFiles as sf, idx (`scan-${sf.name}-${sf.size}-${sf.lastModified}`)}
											<span class="inline-flex items-center gap-1.5 rounded-lg border px-2 py-1 text-[11px] font-semibold max-w-full" style="border-color: var(--border-hairline); background-color: var(--bg-surface); color: var(--ink-primary);">
												<span class="truncate max-w-[180px]">{sf.name}</span>
												<button type="button" onclick={() => (scannedDocFiles = scannedDocFiles.filter((_, i) => i !== idx))} class="hover:opacity-75 cursor-pointer shrink-0" style="color: var(--ink-muted);" aria-label="Hapus {sf.name}">
													<X class="h-3 w-3" />
												</button>
											</span>
										{/each}
									</div>
								{:else}
									<p class="text-[11px]" style="color: var(--ink-muted);">Opsional (maks {ORDER_FILE_LIMITS.scanned_doc} file) — logbook tulis tangan, lembar pengesahan, surat, atau nota hasil scan.</p>
								{/if}
							</div>

							<!-- Domain 4: Foto Dokumentasi (max 10) -->
							<div class="rounded-xl border p-3.5 space-y-2" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<div class="flex flex-wrap items-center justify-between gap-2">
									<div class="flex items-center gap-2 text-xs font-bold" style="color: var(--ink-primary);">
										<span class="h-6 w-6 rounded-lg inline-flex items-center justify-center bg-emerald-500/15 text-emerald-700 dark:text-emerald-300">
											<ImageIcon class="h-3.5 w-3.5" />
										</span>
										<span>Foto Dokumentasi ({photoFiles.length}/{ORDER_FILE_LIMITS.photo})</span>
										<span class="text-[10px] font-semibold px-1.5 py-0.5 rounded" style="background-color: var(--bg-subtle); color: var(--ink-muted);">
											.png / .jpg / .webp / .jfif / .gif
										</span>
									</div>
									<label class="btn-ghost text-[11px] py-1 px-2.5 {photoFiles.length >= ORDER_FILE_LIMITS.photo ? 'opacity-50 pointer-events-none' : 'cursor-pointer'}">
										<Upload class="h-3 w-3" />
										{photoFiles.length >= ORDER_FILE_LIMITS.photo ? 'Maks Tercapai' : 'Tambah Foto'}
										<input type="file" accept="image/png,image/jpeg,image/webp,image/gif,image/bmp,image/avif,.png,.jpg,.jpeg,.webp,.jfif,.gif,.bmp,.avif" multiple disabled={photoFiles.length >= ORDER_FILE_LIMITS.photo} class="hidden" onchange={handlePhotosChange} />
									</label>
								</div>
								{#if photoFiles.length > 0}
									<div class="flex flex-wrap gap-1.5">
										{#each photoFiles as pf, idx (`${pf.name}-${pf.size}-${pf.lastModified}`)}
											<span class="inline-flex items-center gap-1.5 rounded-lg border px-2 py-1 text-[11px] font-semibold max-w-full" style="border-color: var(--border-hairline); background-color: var(--bg-surface); color: var(--ink-primary);">
												<span class="truncate max-w-[180px]">{pf.name}</span>
												<button type="button" onclick={() => (photoFiles = photoFiles.filter((_, i) => i !== idx))} class="hover:opacity-75 cursor-pointer shrink-0" style="color: var(--ink-muted);" aria-label="Hapus {pf.name}">
													<X class="h-3 w-3" />
												</button>
											</span>
										{/each}
									</div>
								{:else}
									<p class="text-[11px]" style="color: var(--ink-muted);">Opsional (maks {ORDER_FILE_LIMITS.photo} file) — bisa pilih beberapa kali, foto tidak akan tertimpa.</p>
								{/if}
							</div>
						</div>
					</div>

					<div class="rounded-xl border p-3.5 flex items-start gap-2.5 text-xs" style="border-color: var(--accent-soft-border); background-color: var(--accent-soft); color: var(--ink-secondary);">
						<ShieldCheck class="h-4 w-4 shrink-0 mt-0.5 text-[#2563EB]" />
						<p>
							Data pribadimu (nama, WA, sekolah/kampus, perusahaan) aman dan hanya dipakai untuk pengerjaan laporanmu. Estimasi akhir akan dikonfirmasi lewat WhatsApp sebelum pengerjaan dimulai.
						</p>
					</div>

					<div class="flex justify-end">
						<button type="submit" class="btn-cobalt w-full sm:w-auto px-6 py-2.5" disabled={submitting}>
							<Upload class="h-4 w-4" />
							{submitting ? 'Mengirim & Menganalisis Panduan...' : 'Kirim Order Sekarang'}
						</button>
					</div>
				</form>
			{/if}
		{:else}
			<!-- Public Status Lookup (Verified via Order Code + Phone) -->
			<div class="paper-card p-5 sm:p-8 space-y-5">
				<div class="space-y-1">
					<h2 class="text-base sm:text-lg font-extrabold" style="color: var(--ink-primary);">
						Cek Progres Order
					</h2>
					<p class="text-xs sm:text-sm" style="color: var(--ink-muted);">
						Masukkan kode order (<span class="font-mono font-semibold">DF-...</span>) dan nomor WhatsApp yang dipakai saat pemesanan untuk melihat progres terbaru.
					</p>
				</div>

				<form onsubmit={handleLookup} class="grid grid-cols-1 md:grid-cols-[1fr_1fr_auto] gap-2.5 items-end">
					<label class="block space-y-1.5">
						<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
							Kode Order
						</span>
						<input
							type="text"
							class="archival-input font-mono uppercase w-full"
							placeholder="DF-261227-AB12"
							bind:value={lookupCode}
							required
						/>
					</label>
					<label class="block space-y-1.5">
						<span class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
							Nomor WhatsApp / Telepon
						</span>
						<div class="relative">
							<Phone class="h-4 w-4 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" style="color: var(--ink-muted);" />
							<input
								type="tel"
								class="archival-input pl-9 w-full"
								placeholder="0812xxxx / +62812xxxx"
								bind:value={lookupPhone}
								required
							/>
						</div>
					</label>
					<button type="submit" class="btn-cobalt shrink-0 h-[42px] px-5" disabled={lookingUp}>
						<Search class="h-4 w-4" />
						{lookingUp ? 'Mencari...' : 'Cek Progres'}
					</button>
				</form>

				{#if lookupError}
					<div class="rounded-xl border p-3.5 text-sm font-medium" style="background-color: var(--danger-soft); border-color: var(--danger-border); color: var(--danger);">
						{lookupError}
					</div>
				{/if}

				{#if lookupResult}
					<div class="space-y-5 pt-2 border-t" style="border-color: var(--border-hairline);">
						<div class="flex flex-wrap items-start justify-between gap-3">
							<div class="space-y-0.5">
								<p class="font-mono text-lg sm:text-xl font-extrabold" style="color: var(--ink-primary);">
									{lookupResult.order_code}
								</p>
								<p class="text-xs font-semibold" style="color: var(--ink-secondary);">
									Atas nama: <span class="font-bold" style="color: var(--ink-primary);">{lookupResult.client_name_masked}</span>
									· <span class="uppercase">{lookupResult.report_type}</span>
									· {lookupResult.package_type === 'paket_lengkap' ? 'Paket Lengkap' : 'Paket Rapi'}
								</p>
							</div>
							<span class="pill-label pill-cobalt">
								{lookupResult.status_label || ORDER_STATUS_META[lookupResult.status]?.label || lookupResult.status}
							</span>
						</div>

						<!-- Status Summary & Progress Bar -->
						<div class="rounded-xl border p-4 space-y-2.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
							<div class="flex items-center justify-between gap-3">
								<p class="text-xs sm:text-sm font-semibold" style="color: var(--ink-primary);">
									{lookupResult.status_description || ORDER_STATUS_META[lookupResult.status]?.description || ''}
								</p>
								<span class="text-xs font-extrabold tabular-nums shrink-0" style="color: var(--accent-text);">
									{lookupResult.progress_percent}%
								</span>
							</div>
							<div class="h-2.5 w-full rounded-full overflow-hidden" style="background-color: var(--bg-subtle);">
								<div
									class="h-full rounded-full transition-all duration-300"
									style="width: {Math.max(4, Math.min(100, lookupResult.progress_percent))}%; background-color: var(--accent);"
								></div>
							</div>
						</div>

						<!-- Progress Pills -->
						<div class="grid grid-cols-2 sm:grid-cols-4 md:grid-cols-7 gap-2">
							{#each pipelineSteps as step, idx (step)}
								<div
									class="rounded-xl border px-2.5 py-2 text-center text-[11px] font-bold"
									style={idx === pipelineSteps.indexOf(lookupResult.status)
										? 'background-color: var(--accent); border-color: var(--accent); color: #ffffff;'
										: idx < pipelineSteps.indexOf(lookupResult.status)
											? 'background-color: var(--accent-soft); border-color: var(--accent-soft-border); color: var(--accent-text);'
											: 'background-color: var(--bg-elevated); border-color: var(--border-hairline); color: var(--ink-muted);'}
								>
									{ORDER_STATUS_META[step]?.shortLabel ?? step}
								</div>
							{/each}
						</div>

						<div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3 text-sm">
							<div class="rounded-xl border p-3.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Estimasi Biaya</p>
								<p class="font-extrabold tabular-nums mt-0.5" style="color: var(--ink-primary);">
									{formatIdr(lookupResult.estimated_total_idr)}
								</p>
								<p class="text-[11px] mt-0.5" style="color: var(--ink-muted);">
									{#if lookupResult.urgency_level}
										Urgensi: <span class="capitalize font-semibold">{lookupResult.urgency_level}</span>
									{/if}
									{#if lookupResult.estimated_pages}
										· ±{lookupResult.estimated_pages} hal
									{/if}
								</p>
							</div>
							<div class="rounded-xl border p-3.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">File .docx</p>
								<p class="font-extrabold mt-0.5" style="color: var(--ink-primary);">
									{lookupResult.has_docx ? 'Sudah Dibangun' : 'Menunggu Proses'}
								</p>
								{#if lookupResult.generated_docx_filename}
									<p class="text-[11px] font-mono truncate mt-0.5" style="color: var(--ink-muted);" title={lookupResult.generated_docx_filename}>
										{lookupResult.generated_docx_filename}
									</p>
								{/if}
							</div>
							<div class="rounded-xl border p-3.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Target Deadline</p>
								<p class="font-extrabold mt-0.5" style="color: var(--ink-primary);">
									{formatShortDate(lookupResult.deadline_at)}
								</p>
								<p class="text-[11px] mt-0.5" style="color: var(--ink-muted);">
									Masuk: {formatShortDate(lookupResult.created_at)}
								</p>
							</div>
							<div class="rounded-xl border p-3.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Update Terakhir</p>
								<p class="font-extrabold mt-0.5" style="color: var(--ink-primary);">
									{formatShortDate(lookupResult.updated_at)}
								</p>
								{#if lookupResult.completed_at}
									<p class="text-[11px] font-semibold mt-0.5 text-emerald-600 dark:text-emerald-400">
										Selesai: {formatShortDate(lookupResult.completed_at)}
									</p>
								{/if}
							</div>
						</div>

						{#if lookupResult.qa_score !== null || lookupResult.needs_client_confirmation_count > 0}
							<div class="rounded-xl border p-3.5 flex flex-wrap items-center justify-between gap-3" style="border-color: var(--accent-soft-border); background-color: var(--accent-soft);">
								<div class="space-y-0.5">
									<p class="text-xs font-extrabold uppercase tracking-[0.05em]" style="color: var(--accent-text);">
										Hasil Pemeriksaan Kualitas (QA)
									</p>
									<p class="text-xs sm:text-sm" style="color: var(--ink-primary);">
										{#if lookupResult.needs_client_confirmation_count > 0}
											Ada <strong>{lookupResult.needs_client_confirmation_count}</strong> bagian bertanda <span class="font-mono text-xs">[PERLU KONFIRMASI KLIEN]</span> yang akan kami konfirmasi lewat WhatsApp.
										{:else}
											Seluruh data utama laporan sudah lengkap tanpa catatan konfirmasi tambahan.
										{/if}
									</p>
								</div>
								{#if lookupResult.qa_score !== null}
									<div class="rounded-xl px-3.5 py-2 text-center shrink-0" style="background-color: var(--bg-surface); border: 1px solid var(--border-hairline);">
										<p class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Skor QA</p>
										<p class="text-lg font-extrabold tabular-nums" style="color: var(--ink-primary);">
											{lookupResult.qa_score}/100
										</p>
									</div>
								{/if}
							</div>
						{/if}

						{#if lookupResult.outline_chapters && lookupResult.outline_chapters.length > 0}
							<div class="rounded-xl border p-4 space-y-2.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
								<p class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
									Daftar Bab yang Disusun ({lookupResult.outline_chapters.length} Bab)
								</p>
								<ul class="grid grid-cols-1 sm:grid-cols-2 gap-1.5 text-xs sm:text-sm">
									{#each lookupResult.outline_chapters as chapter, idx (`ch-${idx}`)}
										<li class="flex items-start gap-2 rounded-lg px-2.5 py-1.5 border" style="border-color: var(--border-hairline); background-color: var(--bg-surface); color: var(--ink-primary);">
											<FileText class="h-3.5 w-3.5 mt-0.5 shrink-0" style="color: var(--accent-text);" />
											<span>{chapter}</span>
										</li>
									{/each}
								</ul>
							</div>
						{/if}
					</div>
				{/if}
			</div>
		{/if}
	</main>

	<footer class="border-t py-4 text-center text-xs" style="border-color: var(--border-hairline); color: var(--ink-muted);">
		diformat.id • Layanan Formatin &amp; Rapihin Laporan Akademik/Organisasi
	</footer>
</div>
