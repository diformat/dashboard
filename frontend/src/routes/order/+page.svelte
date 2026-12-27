<script lang="ts">
	import { api } from '#lib/api.ts';
	import {
		copyToClipboard,
		formatIdr,
		formatShortDate,
		ORDER_STATUS_META
	} from '#lib/format.ts';
	import type {
		PackageType,
		PublicOrderCreateResponse,
		PublicOrderStatusResponse,
		ReportType
	} from '#lib/types.ts';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import DiformatLogo from '#lib/components/DiformatLogo.svelte';
	import { theme } from '#lib/stores/theme.svelte.ts';
	import {
		CheckCircle2,
		Copy,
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
		Phone
	} from 'lucide-svelte';

	let activeTab = $state<'form' | 'status'>('form');

	// Form state
	let clientName = $state('');
	let clientWa = $state('');
	let reportType = $state<ReportType>('pkl');
	let packageType = $state<PackageType>('paket_lengkap');
	let deadlineLocal = $state(defaultDeadlineValue());
	let rawNotes = $state('');
	let guidelineText = $state('');

	let rawDocxFile = $state<File | null>(null);
	let guidelineFile = $state<File | null>(null);
	let photoFiles = $state<File[]>([]);

	let submitting = $state(false);
	let createdOrder = $state<PublicOrderCreateResponse | null>(null);

	// Lookup state
	let lookupCode = $state('');
	let lookupPhone = $state('');
	let lookingUp = $state(false);
	let lookupResult = $state<PublicOrderStatusResponse | null>(null);
	let lookupError = $state('');

	function defaultDeadlineValue(): string {
		const dt = new Date(Date.now() + 4 * 24 * 60 * 60 * 1000);
		const pad = (n: number) => String(n).padStart(2, '0');
		return `${dt.getFullYear()}-${pad(dt.getMonth() + 1)}-${pad(dt.getDate())}T${pad(dt.getHours())}:00`;
	}

	function handleDocxChange(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		rawDocxFile = input.files?.[0] ?? null;
	}

	function handleGuidelineChange(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		guidelineFile = input.files?.[0] ?? null;
	}

	function handlePhotosChange(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		photoFiles = input.files ? Array.from(input.files) : [];
	}

	async function handleSubmit(e: SubmitEvent) {
		e.preventDefault();
		if (!clientName.trim() || !clientWa.trim()) {
			toast.error('Nama dan nomor WhatsApp wajib diisi ya.');
			return;
		}
		if (!deadlineLocal) {
			toast.error('Pilih target deadline terlebih dahulu.');
			return;
		}

		submitting = true;
		try {
			const fd = new FormData();
			fd.set('client_name', clientName.trim());
			fd.set('client_wa', clientWa.trim());
			fd.set('report_type', reportType);
			fd.set('package_type', packageType);
			fd.set('deadline_at', new Date(deadlineLocal).toISOString());
			fd.set('raw_notes', rawNotes.trim());
			fd.set('guideline_text', guidelineText.trim());
			if (rawDocxFile) fd.append('raw_docx', rawDocxFile);
			if (guidelineFile) fd.append('guideline', guidelineFile);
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
		rawNotes = '';
		guidelineText = '';
		rawDocxFile = null;
		guidelineFile = null;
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
									<span class="pill-label pill-cobalt">Rp 65rb+</span>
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
									<span class="rounded-full bg-[#FEF08A] text-[#0F172A] px-2.5 py-0.5 text-[10px] font-bold uppercase tracking-[0.06em]">Rp 145rb+</span>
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

						<div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
							<label class="rounded-xl border border-dashed p-3.5 cursor-pointer hover:border-[#2563EB] transition-colors space-y-1.5" style="border-color: var(--border-strong); background-color: var(--bg-elevated);">
								<div class="flex items-center gap-1.5 text-xs font-bold" style="color: var(--ink-primary);">
									<FileText class="h-4 w-4 text-[#2563EB]" />
									File .docx Mentah
								</div>
								<p class="text-[11px] truncate" style="color: var(--ink-muted);">
									{rawDocxFile ? rawDocxFile.name : 'Opsional (.docx/.txt)'}
								</p>
								<input type="file" accept=".docx,.doc,.txt" class="hidden" onchange={handleDocxChange} />
							</label>

							<label class="rounded-xl border border-dashed p-3.5 cursor-pointer hover:border-[#2563EB] transition-colors space-y-1.5" style="border-color: var(--border-strong); background-color: var(--bg-elevated);">
								<div class="flex items-center gap-1.5 text-xs font-bold" style="color: var(--ink-primary);">
									<BookOpen class="h-4 w-4 text-[#2563EB]" />
									Buku Panduan
								</div>
								<p class="text-[11px] truncate" style="color: var(--ink-muted);">
									{guidelineFile ? guidelineFile.name : 'Opsional (.pdf/.docx/.txt)'}
								</p>
								<input type="file" accept=".pdf,.docx,.txt,.md" class="hidden" onchange={handleGuidelineChange} />
							</label>

							<label class="rounded-xl border border-dashed p-3.5 cursor-pointer hover:border-[#2563EB] transition-colors space-y-1.5" style="border-color: var(--border-strong); background-color: var(--bg-elevated);">
								<div class="flex items-center gap-1.5 text-xs font-bold" style="color: var(--ink-primary);">
									<ImageIcon class="h-4 w-4 text-[#2563EB]" />
									Foto Kegiatan
								</div>
								<p class="text-[11px] truncate" style="color: var(--ink-muted);">
									{photoFiles.length > 0 ? `${photoFiles.length} foto dipilih` : 'Opsional (bisa banyak)'}
								</p>
								<input type="file" accept="image/*" multiple class="hidden" onchange={handlePhotosChange} />
							</label>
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
