<script lang="ts">
	import { onDestroy } from 'svelte';
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import { api } from '#lib/api.ts';
	import {
		formatBytes,
		formatRelativeTime,
		formatShortDate,
		fromLocalDatetimeInputValue,
		isScheduleOverdue,
		normalizeHashtagsInput,
		parseTagInput,
		toLocalDatetimeInputValue
	} from '#lib/format.ts';
	import { convertBlobToJpegFile } from '#lib/imageConvert.ts';
	import type {
		AspectRatio,
		CarouselDetail,
		CarouselStatus,
		InstagramPreflightResponse
	} from '#lib/types.ts';
	import StatusBadge from '#lib/components/StatusBadge.svelte';
	import InstagramPreview from '#lib/components/InstagramPreview.svelte';
	import ActivityTimeline from '#lib/components/ActivityTimeline.svelte';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import { inbox } from '#lib/stores/inbox.svelte.ts';
	import {
		ArrowLeft,
		Save,
		CheckCircle2,
		Send,
		Archive,
		Trash2,
		Unlock,
		AlertTriangle,
		ImagePlus,
		ArrowUp,
		ArrowDown,
		ExternalLink,
		Eye,
		Camera,
		WandSparkles,
		RefreshCw
	} from 'lucide-svelte';

	const id = $derived(page.params.id ?? '');

	let detail = $state<CarouselDetail | null>(null);
	let preflight = $state<InstagramPreflightResponse | null>(null);
	let loadingPreflight = $state(false);
	let convertingJpeg = $state(false);
	let publishingNow = $state(false);
	let slideBusy = $state(false);
	let loading = $state(true);
	let saving = $state(false);
	let uploading = $state(false);
	let showDeleteConfirm = $state(false);

	// Editable form state
	let title = $state('');
	let caption = $state('');
	let hashtagsText = $state('');
	let category = $state('');
	let tagsText = $state('');
	let notes = $state('');
	let aspectRatio = $state<AspectRatio>('4:5');
	let scheduledLocal = $state('');
	let externalId = $state('');
	let slideAlts = $state<Record<string, string>>({});

	const liveHashtags = $derived(normalizeHashtagsInput(hashtagsText));
	const overdue = $derived(detail ? isScheduleOverdue(detail.scheduled_at, detail.status) : false);
	const anyBusy = $derived(saving || uploading || convertingJpeg || publishingNow || slideBusy);

	let loadSeq = 0;
	let lastLoadedId = '';
	let destroyed = false;

	async function loadPreflight(carouselId: string, seq = loadSeq) {
		loadingPreflight = true;
		try {
			const res = await api.getCarouselInstagramPreflight(carouselId);
			if (destroyed || seq !== loadSeq) return;
			preflight = res;
		} catch {
			if (destroyed || seq !== loadSeq) return;
			preflight = null;
		} finally {
			if (!destroyed && seq === loadSeq) {
				loadingPreflight = false;
			}
		}
	}

	function syncFromDetail(d: CarouselDetail, seq = loadSeq) {
		detail = d;
		title = d.title;
		caption = d.caption;
		hashtagsText = d.hashtags.join(' ');
		category = d.category ?? '';
		tagsText = d.tags.join(', ');
		notes = d.notes;
		aspectRatio = d.aspect_ratio;
		scheduledLocal = toLocalDatetimeInputValue(d.scheduled_at);
		externalId = d.external_id ?? '';
		const alts: Record<string, string> = {};
		for (const s of d.slides) {
			alts[s.id] = s.alt_text;
		}
		slideAlts = alts;
		void loadPreflight(d.id, seq);
	}

	function syncSlidesOnly(d: CarouselDetail, seq = loadSeq, updatedSlideId?: string) {
		detail = d;
		const alts: Record<string, string> = {};
		for (const s of d.slides) {
			if (updatedSlideId && s.id === updatedSlideId) {
				alts[s.id] = s.alt_text;
			} else if (Object.prototype.hasOwnProperty.call(slideAlts, s.id)) {
				alts[s.id] = slideAlts[s.id];
			} else {
				alts[s.id] = s.alt_text;
			}
		}
		slideAlts = alts;
		void loadPreflight(d.id, seq);
	}

	let publishPollTimer: ReturnType<typeof setInterval> | null = null;
	let pollInFlight = false;

	function stopPublishPolling() {
		if (publishPollTimer) {
			clearInterval(publishPollTimer);
			publishPollTimer = null;
		}
		pollInFlight = false;
	}

	function startPublishPolling(carouselId: string, seq = loadSeq) {
		if (publishPollTimer) return;
		publishPollTimer = setInterval(async () => {
			if (pollInFlight || destroyed || seq !== loadSeq) return;
			pollInFlight = true;
			try {
				const fresh = await api.getCarousel(carouselId);
				if (destroyed || seq !== loadSeq) return;
				if (fresh.status === 'published') {
					stopPublishPolling();
					syncSlidesOnly(fresh, seq);
					await inbox.refresh();
					toast.success('Carousel berhasil dipublish ke Instagram!');
				} else if (fresh.status === 'failed') {
					stopPublishPolling();
					syncSlidesOnly(fresh, seq);
					await inbox.refresh();
					toast.error(fresh.last_error || 'Publish Instagram gagal.');
				} else if (fresh.status !== 'publishing') {
					stopPublishPolling();
					syncSlidesOnly(fresh, seq);
					await inbox.refresh();
				} else {
					detail = fresh;
				}
			} catch {
				// Ignore transient network hiccups during polling
			} finally {
				pollInFlight = false;
			}
		}, 2500);
	}

	onDestroy(() => {
		destroyed = true;
		stopPublishPolling();
	});

	async function loadDetail(targetId = id) {
		if (!targetId) return;
		stopPublishPolling();
		const seq = ++loadSeq;
		loading = true;
		try {
			const d = await api.getCarousel(targetId);
			if (destroyed || seq !== loadSeq) return;
			syncFromDetail(d, seq);
			if (d.status === 'publishing') {
				startPublishPolling(d.id, seq);
			}
		} catch (err) {
			if (destroyed || seq !== loadSeq) return;
			detail = null;
			toast.error(err instanceof Error ? err.message : 'Gagal memuat carousel');
		} finally {
			if (!destroyed && seq === loadSeq) {
				loading = false;
			}
		}
	}

	async function handleConvertAllToJpeg() {
		if (!detail || !preflight || preflight.non_jpeg_slide_ids.length === 0 || anyBusy) return;
		const seq = loadSeq;
		const carouselId = detail.id;
		const targetSlides = detail.slides.filter((s) =>
			preflight?.non_jpeg_slide_ids.includes(s.id)
		);
		let latest: CarouselDetail | null = null;
		convertingJpeg = true;
		try {
			for (const slide of targetSlides) {
				const rawBlob = await api.getSlideRawBlob(carouselId, slide.id);
				const jpegFile = await convertBlobToJpegFile(rawBlob, slide.filename, 0.92);
				latest = await api.replaceSlideFile(carouselId, slide.id, jpegFile);
				if (destroyed || seq !== loadSeq) return;
			}
			toast.success(`${targetSlides.length} slide dikonversi ke JPEG dan siap publish Instagram API.`);
		} catch (err) {
			if (!destroyed && seq === loadSeq) {
				toast.error(err instanceof Error ? err.message : 'Gagal mengonversi slide ke JPEG');
			}
		} finally {
			if (latest && !destroyed && seq === loadSeq) {
				syncSlidesOnly(latest, seq);
			}
			if (!destroyed && seq === loadSeq) {
				convertingJpeg = false;
			}
		}
	}

	async function handlePublishNow() {
		if (!detail || anyBusy) return;
		const seq = loadSeq;
		const carouselId = detail.id;
		publishingNow = true;
		try {
			const updated = await api.publishCarouselNow(carouselId, true, true);
			if (destroyed || seq !== loadSeq) return;
			syncSlidesOnly(updated, seq);
			await inbox.refresh();
			if (updated.status === 'publishing') {
				toast.success('Sedang mengirim carousel ke Instagram di latar belakang...');
				startPublishPolling(updated.id, seq);
			} else if (updated.status === 'published') {
				stopPublishPolling();
				toast.success('Carousel berhasil dipublikasikan ke Instagram via Unified Login!');
			}
		} catch (err) {
			if (destroyed || seq !== loadSeq) return;
			toast.error(err instanceof Error ? err.message : 'Gagal mempublikasikan ke Instagram');
			await loadDetail(carouselId);
		} finally {
			if (!destroyed && seq === loadSeq) {
				publishingNow = false;
			}
		}
	}

	async function saveMetadata(e?: SubmitEvent) {
		e?.preventDefault();
		if (!detail || anyBusy) return;
		const seq = loadSeq;
		saving = true;
		try {
			const updated = await api.updateCarousel(detail.id, {
				title: title.trim(),
				caption,
				hashtags: normalizeHashtagsInput(hashtagsText),
				category: category.trim() || null,
				tags: parseTagInput(tagsText),
				notes,
				aspect_ratio: aspectRatio,
				scheduled_at: fromLocalDatetimeInputValue(scheduledLocal),
				external_id: externalId.trim() || null
			});
			if (destroyed || seq !== loadSeq) return;
			syncFromDetail(updated, seq);
			toast.success('Perubahan metadata tersimpan');
		} catch (err) {
			if (!destroyed && seq === loadSeq) {
				toast.error(err instanceof Error ? err.message : 'Gagal menyimpan perubahan');
			}
		} finally {
			if (!destroyed && seq === loadSeq) {
				saving = false;
			}
		}
	}

	async function changeStatus(next: CarouselStatus) {
		if (!detail || anyBusy) return;
		const seq = loadSeq;
		stopPublishPolling();
		saving = true;
		try {
			const updated = await api.updateCarousel(detail.id, { status: next });
			if (destroyed || seq !== loadSeq) return;
			syncSlidesOnly(updated, seq);
			await inbox.refresh();
			toast.success(`Status diubah menjadi ${next}`);
		} catch (err) {
			if (!destroyed && seq === loadSeq) {
				toast.error(err instanceof Error ? err.message : 'Gagal mengubah status');
			}
		} finally {
			if (!destroyed && seq === loadSeq) {
				saving = false;
			}
		}
	}

	async function handleUnlock() {
		if (!detail || anyBusy) return;
		const seq = loadSeq;
		stopPublishPolling();
		saving = true;
		try {
			const updated = await api.unlockCarousel(detail.id);
			if (destroyed || seq !== loadSeq) return;
			syncSlidesOnly(updated, seq);
			await inbox.refresh();
			toast.success('Carousel di-unlock dan dikembalikan ke Ready');
		} catch (err) {
			if (!destroyed && seq === loadSeq) {
				toast.error(err instanceof Error ? err.message : 'Gagal unlock carousel');
			}
		} finally {
			if (!destroyed && seq === loadSeq) {
				saving = false;
			}
		}
	}

	async function handleAddSlides(e: Event) {
		if (!detail || anyBusy) return;
		const input = e.currentTarget as HTMLInputElement;
		const files = Array.from(input.files ?? []);
		input.value = '';
		if (files.length === 0) return;

		const seq = loadSeq;
		uploading = true;
		try {
			const updated = await api.addSlides(detail.id, files);
			if (destroyed || seq !== loadSeq) return;
			syncSlidesOnly(updated, seq);
			toast.success(`${files.length} slide berhasil ditambahkan`);
		} catch (err) {
			if (!destroyed && seq === loadSeq) {
				toast.error(err instanceof Error ? err.message : 'Gagal upload slide');
			}
		} finally {
			if (!destroyed && seq === loadSeq) {
				uploading = false;
			}
		}
	}

	async function moveSlide(index: number, delta: number) {
		if (!detail || anyBusy) return;
		const target = index + delta;
		if (target < 0 || target >= detail.slides.length) return;
		const orderedIds = detail.slides.map((s) => s.id);
		const [moved] = orderedIds.splice(index, 1);
		orderedIds.splice(target, 0, moved);

		const seq = loadSeq;
		slideBusy = true;
		try {
			const updated = await api.reorderSlides(detail.id, orderedIds);
			if (destroyed || seq !== loadSeq) return;
			syncSlidesOnly(updated, seq);
			toast.success('Urutan slide diperbarui');
		} catch (err) {
			if (!destroyed && seq === loadSeq) {
				toast.error(err instanceof Error ? err.message : 'Gagal mengubah urutan slide');
			}
		} finally {
			if (!destroyed && seq === loadSeq) {
				slideBusy = false;
			}
		}
	}

	async function saveSlideAlt(slideId: string) {
		if (!detail || anyBusy) return;
		const seq = loadSeq;
		slideBusy = true;
		try {
			const updated = await api.updateSlideAlt(detail.id, slideId, slideAlts[slideId] ?? '');
			if (destroyed || seq !== loadSeq) return;
			syncSlidesOnly(updated, seq, slideId);
			toast.success('Alt text slide disimpan');
		} catch (err) {
			if (!destroyed && seq === loadSeq) {
				toast.error(err instanceof Error ? err.message : 'Gagal menyimpan alt text');
			}
		} finally {
			if (!destroyed && seq === loadSeq) {
				slideBusy = false;
			}
		}
	}

	async function removeSlide(slideId: string) {
		if (!detail || anyBusy) return;
		const seq = loadSeq;
		slideBusy = true;
		try {
			const updated = await api.deleteSlide(detail.id, slideId);
			if (destroyed || seq !== loadSeq) return;
			syncSlidesOnly(updated, seq);
			toast.success('Slide dihapus dari database & storage');
		} catch (err) {
			if (!destroyed && seq === loadSeq) {
				toast.error(err instanceof Error ? err.message : 'Gagal menghapus slide');
			}
		} finally {
			if (!destroyed && seq === loadSeq) {
				slideBusy = false;
			}
		}
	}

	async function confirmHardDelete() {
		if (!detail || anyBusy) return;
		stopPublishPolling();
		saving = true;
		try {
			await api.deleteCarousel(detail.id);
			await inbox.refresh();
			toast.success('Carousel dan seluruh file slide dihapus permanen');
			goto('/');
		} catch (err) {
			if (!destroyed) {
				toast.error(err instanceof Error ? err.message : 'Gagal menghapus carousel');
				saving = false;
			}
		}
	}

	$effect(() => {
		const nextId = id;
		if (!nextId || nextId === lastLoadedId) return;
		lastLoadedId = nextId;
		showDeleteConfirm = false;
		saving = false;
		uploading = false;
		convertingJpeg = false;
		publishingNow = false;
		slideBusy = false;
		void loadDetail(nextId);
		return () => {
			stopPublishPolling();
		};
	});
</script>

<svelte:head>
	<title>{detail ? `${detail.title} — diformat.id` : 'Carousel Workbench — diformat.id'}</title>
</svelte:head>

{#if loading}
	<div class="paper-card p-10 text-center text-sm" style="color: var(--ink-muted);">
		Memuat detail carousel...
	</div>
{:else if !detail}
	<div class="paper-card p-10 text-center space-y-3">
		<p class="text-base font-bold" style="color: var(--ink-primary);">Carousel tidak ditemukan</p>
		<a href="/" class="btn-ghost">
			<ArrowLeft class="h-4 w-4" />
			Meja Kerja Designer
		</a>
	</div>
{:else}
	<div class="space-y-5">
		<!-- Top Action Header -->
		<div class="flex flex-col gap-3">
			<div class="flex items-center gap-2 text-xs font-semibold" style="color: var(--ink-muted);">
				<a href="/" class="inline-flex items-center gap-1 hover:underline" style="color: var(--ink-secondary);">
					<ArrowLeft class="h-3.5 w-3.5" />
					Meja Kerja Designer
				</a>
				<span>/</span>
				<span class="font-mono truncate">{detail.id}</span>
			</div>

			<div class="flex flex-col lg:flex-row lg:items-center justify-between gap-4">
				<div class="space-y-1.5 min-w-0">
					<div class="flex flex-wrap items-center gap-2.5">
						<StatusBadge status={detail.status} {overdue} />
						{#if detail.external_id}
							<span class="font-mono text-[11px] px-2 py-0.5 rounded-md border" style="border-color: var(--border-hairline); background-color: var(--bg-subtle); color: var(--ink-secondary);">
								ext: {detail.external_id}
							</span>
						{/if}
					</div>
					<h1 class="text-2xl sm:text-[28px] font-extrabold tracking-[-0.025em] truncate" style="color: var(--ink-primary);">
						{detail.title}
					</h1>
				</div>

				<div class="flex flex-wrap items-center gap-2 shrink-0">
					{#if detail.status === 'draft'}
						<button type="button" onclick={() => changeStatus('in_review')} class="btn-ghost" disabled={saving}>
							<Send class="h-4 w-4" />
							Submit Review
						</button>
						<button type="button" onclick={() => changeStatus('ready')} class="btn-cobalt" disabled={saving}>
							<CheckCircle2 class="h-4 w-4" />
							Approve → Ready
						</button>
					{:else if detail.status === 'in_review'}
						<button type="button" onclick={() => changeStatus('draft')} class="btn-ghost" disabled={saving}>
							Kembalikan ke Draft
						</button>
						<button type="button" onclick={() => changeStatus('ready')} class="btn-cobalt" disabled={saving}>
							<CheckCircle2 class="h-4 w-4" />
							Approve → Ready
						</button>
					{:else if detail.status === 'ready'}
						<button type="button" onclick={() => changeStatus('draft')} class="btn-ghost" disabled={saving}>
							Tarik ke Draft
						</button>
					{:else if detail.status === 'publishing' || detail.status === 'failed'}
						<button type="button" onclick={handleUnlock} class="btn-cobalt" disabled={saving}>
							<Unlock class="h-4 w-4" />
							Unlock / Retry → Ready
						</button>
					{:else if detail.status === 'archived'}
						<button type="button" onclick={() => changeStatus('draft')} class="btn-cobalt" disabled={saving}>
							Restore ke Draft
						</button>
					{/if}

					{#if detail.status !== 'archived' && detail.status !== 'published'}
						<button type="button" onclick={() => changeStatus('archived')} class="btn-ghost" disabled={saving}>
							<Archive class="h-4 w-4" />
							Archive
						</button>
					{/if}

					<button type="button" onclick={() => (showDeleteConfirm = true)} class="btn-danger" disabled={saving}>
						<Trash2 class="h-4 w-4" />
						Delete
					</button>
				</div>
			</div>
		</div>

		<!-- Status Callout Banners -->
		{#if detail.status === 'in_review'}
			<div class="rounded-xl border border-[#FDE047] bg-[#FEF08A] text-[#0F172A] px-4 py-3 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
				<div class="flex items-start gap-2.5 text-sm">
					<Eye class="h-4 w-4 shrink-0 mt-0.5" />
					<div>
						<p class="font-bold">Menunggu review lu (Human-in-the-Loop)</p>
						<p class="text-xs opacity-80 mt-0.5">
							Cek preview Instagram di kanan &amp; pastikan tidak ada typo atau istilah yang kurang sesuai branding layanan rapi dokumen, lalu klik Approve → Ready.
						</p>
					</div>
				</div>
				<button type="button" onclick={() => changeStatus('ready')} class="btn-cobalt text-xs shrink-0" disabled={saving}>
					<CheckCircle2 class="h-3.5 w-3.5" />
					Approve → Ready
				</button>
			</div>
		{:else if detail.status === 'failed'}
			<div
				class="rounded-xl border px-4 py-3 flex flex-col sm:flex-row sm:items-center justify-between gap-3"
				style="background-color: var(--danger-soft); border-color: var(--danger-border); color: var(--danger);"
			>
				<div class="flex items-start gap-2.5 text-sm">
					<AlertTriangle class="h-4 w-4 shrink-0 mt-0.5" />
					<div>
						<p class="font-bold">Publish gagal dilaporkan oleh sistem</p>
						<p class="opacity-90 font-mono text-xs mt-0.5">{detail.last_error || 'Unknown error'}</p>
					</div>
				</div>
				<button type="button" onclick={handleUnlock} class="btn-cobalt text-xs shrink-0" disabled={anyBusy}>
					<Unlock class="h-3.5 w-3.5" />
					Reset ke Ready
				</button>
			</div>
		{:else if detail.status === 'publishing'}
			<div
				class="rounded-xl border px-4 py-3 flex flex-col sm:flex-row sm:items-center justify-between gap-3"
				style="background-color: var(--accent-soft); border-color: var(--accent-soft-border); color: var(--accent-text);"
			>
				<div class="flex items-start gap-2.5 text-sm">
					<RefreshCw class="h-4 w-4 shrink-0 mt-0.5 animate-spin" />
					<div>
						<p class="font-bold">Sedang mengirim slide ke Instagram... Halaman akan update otomatis saat selesai.</p>
						<p class="text-xs opacity-90 mt-0.5">
							Diproses oleh: <span class="font-mono">{detail.locked_by || '-'}</span> • Lease habis: {formatShortDate(detail.locked_until)} ({formatRelativeTime(detail.locked_until)})
						</p>
					</div>
				</div>
				<button type="button" onclick={handleUnlock} class="btn-ghost text-xs shrink-0" disabled={anyBusy}>
					<Unlock class="h-3.5 w-3.5" />
					Force Unlock
				</button>
			</div>
		{:else if detail.status === 'published'}
			<div
				class="rounded-xl border px-4 py-3 flex flex-wrap items-center justify-between gap-3 text-sm"
				style="background-color: var(--success-soft); border-color: var(--success-border); color: var(--success);"
			>
				<div class="flex items-center gap-2">
					<CheckCircle2 class="h-4 w-4 shrink-0" />
					<span>
						Berhasil dipublish ke Instagram
						{#if detail.ig_post_id}
							• IG Media ID <strong class="font-mono">{detail.ig_post_id}</strong>
						{/if}
						{#if detail.published_at}
							({formatShortDate(detail.published_at)})
						{/if}
					</span>
				</div>
				{#if detail.ig_permalink}
					<a href={detail.ig_permalink} target="_blank" rel="noopener noreferrer" class="inline-flex items-center gap-1 font-bold underline shrink-0">
						Buka di Instagram <ExternalLink class="h-3.5 w-3.5" />
					</a>
				{/if}
			</div>
		{/if}

		<!-- Two-Column Workbench -->
		<div class="grid grid-cols-1 lg:grid-cols-12 gap-6 items-start">
			<!-- Left Column: Editor + Slides + Timeline -->
			<div class="lg:col-span-7 space-y-6">
				<!-- Metadata Form -->
				<form onsubmit={saveMetadata} class="paper-card p-5 space-y-4">
					<div class="flex items-center justify-between">
						<h2 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
							Metadata Konten
						</h2>
						<button type="submit" class="btn-cobalt text-xs py-1.5 px-3.5" disabled={saving}>
							<Save class="h-3.5 w-3.5" />
							{saving ? 'Menyimpan...' : 'Save Changes'}
						</button>
					</div>

					<div>
						<label for="edit-title" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
							Judul
						</label>
						<input id="edit-title" type="text" class="archival-input" bind:value={title} required />
					</div>

					<div>
						<div class="flex items-center justify-between mb-1">
							<label for="edit-caption" class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-secondary);">
								Caption Instagram
							</label>
							<span class="font-mono text-[11px] tabular-nums {caption.length > 2200 ? 'text-red-500 font-bold' : ''}" style={caption.length > 2200 ? '' : 'color: var(--ink-muted);'}>
								{caption.length} / 2200
							</span>
						</div>
						<textarea id="edit-caption" rows="5" class="archival-input" bind:value={caption}></textarea>
					</div>

					<div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
						<div>
							<label for="edit-hashtags" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
								Hashtags
							</label>
							<input id="edit-hashtags" type="text" class="archival-input" bind:value={hashtagsText} placeholder="#diformat #laporanpkl" />
						</div>
						<div>
							<label for="edit-category" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
								Kategori
							</label>
							<input id="edit-category" type="text" class="archival-input" bind:value={category} placeholder="tips pkl / before-after / lpj" />
						</div>
					</div>

					<div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
						<div>
							<label for="edit-ratio" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
								Aspect Ratio
							</label>
							<select id="edit-ratio" class="archival-input" bind:value={aspectRatio}>
								<option value="4:5">4:5 (Portrait)</option>
								<option value="1:1">1:1 (Square)</option>
							</select>
						</div>
						<div class="sm:col-span-2">
							<label for="edit-schedule" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
								Jadwal Posting (kosongkan = segera saat Ready)
							</label>
							<input id="edit-schedule" type="datetime-local" class="archival-input" bind:value={scheduledLocal} />
						</div>
					</div>

					<div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
						<div>
							<label for="edit-tags" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
								Tags
							</label>
							<input id="edit-tags" type="text" class="archival-input" bind:value={tagsText} placeholder="margin, romawi, daftar-isi" />
						</div>
						<div>
							<label for="edit-ext" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
								External ID
							</label>
							<input id="edit-ext" type="text" class="archival-input font-mono text-xs" bind:value={externalId} />
						</div>
					</div>

					<div>
						<label for="edit-notes" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
							Catatan Internal
						</label>
						<textarea id="edit-notes" rows="2" class="archival-input" bind:value={notes}></textarea>
					</div>
				</form>

				<!-- Slides Manager -->
				<div class="paper-card p-5 space-y-4">
					<div class="flex items-center justify-between gap-3">
						<div>
							<h2 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
								Slides ({detail.slides.length} / 20)
							</h2>
							<p class="text-xs mt-0.5" style="color: var(--ink-muted);">
								Urutan di sini menjadi urutan swipe carousel saat diambil agent.
							</p>
						</div>
						<label class="btn-cobalt text-xs py-1.5 px-3 cursor-pointer shrink-0">
							<input
								type="file"
								accept="image/png,image/jpeg,image/webp"
								multiple
								class="sr-only"
								disabled={uploading}
								onchange={handleAddSlides}
							/>
							<ImagePlus class="h-3.5 w-3.5" />
							{uploading ? 'Mengunggah...' : 'Tambah Slide'}
						</label>
					</div>

					{#if detail.slides.length === 0}
						<div class="rounded-xl border border-dashed py-8 text-center text-sm" style="border-color: var(--border-strong); color: var(--ink-muted);">
							Belum ada slide. Klik tombol <strong>Tambah Slide</strong> untuk upload gambar PNG/JPG/WebP.
						</div>
					{:else}
						<ul class="space-y-3">
							{#each detail.slides as slide, idx (slide.id)}
								<li
									class="flex flex-col sm:flex-row gap-3 rounded-xl border p-3"
									style="border-color: var(--border-hairline); background-color: var(--bg-elevated);"
								>
									<div class="flex items-center gap-3 shrink-0">
										<span class="font-mono text-xs font-extrabold w-6 text-center tabular-nums" style="color: var(--accent-text);">
											{String(idx + 1).padStart(2, '0')}
										</span>
										<img
											src={slide.url}
											alt={slide.alt_text || slide.filename}
											class="h-20 w-16 rounded-lg object-cover border"
											style="border-color: var(--border-hairline);"
										/>
									</div>
									<div class="flex-1 min-w-0 space-y-2">
										<div class="flex flex-wrap items-center justify-between gap-2">
											<p class="text-xs font-bold truncate" style="color: var(--ink-primary);">
												{slide.filename}
											</p>
											<span class="font-mono text-[11px] tabular-nums" style="color: var(--ink-muted);">
												{slide.width}×{slide.height} • {formatBytes(slide.size_bytes)}
											</span>
										</div>
										<div class="flex gap-1.5">
											<input
												type="text"
												class="archival-input text-xs py-1.5"
												placeholder="Alt text untuk aksesibilitas..."
												bind:value={slideAlts[slide.id]}
											/>
											<button type="button" onclick={() => saveSlideAlt(slide.id)} disabled={anyBusy} class="btn-ghost text-xs py-1 px-2.5 shrink-0">
												Simpan
											</button>
										</div>
										<div class="flex items-center justify-between gap-2 pt-0.5">
											<a href={slide.url} target="_blank" rel="noopener noreferrer" class="font-mono text-[10.5px] truncate underline opacity-75 hover:opacity-100" style="color: var(--accent-text);">
												{slide.url}
											</a>
											<div class="flex items-center gap-1 shrink-0">
												<button type="button" onclick={() => moveSlide(idx, -1)} disabled={anyBusy || idx === 0} class="btn-ghost p-1.5" aria-label="Pindah ke atas">
													<ArrowUp class="h-3.5 w-3.5" />
												</button>
												<button type="button" onclick={() => moveSlide(idx, 1)} disabled={anyBusy || idx === detail.slides.length - 1} class="btn-ghost p-1.5" aria-label="Pindah ke bawah">
													<ArrowDown class="h-3.5 w-3.5" />
												</button>
												<button type="button" onclick={() => removeSlide(slide.id)} disabled={anyBusy} class="btn-danger p-1.5" aria-label="Hapus slide">
													<Trash2 class="h-3.5 w-3.5" />
												</button>
											</div>
										</div>
									</div>
								</li>
							{/each}
						</ul>
					{/if}
				</div>

				<!-- Activity Log -->
				<div class="paper-card p-5 space-y-4">
					<h2 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
						Timeline Aktivitas
					</h2>
					<ActivityTimeline activities={detail.activities} />
				</div>
			</div>

			<!-- Right Column: Sticky Unified Login Publish + Live Instagram Preview -->
			<div class="lg:col-span-5 lg:sticky lg:top-20 space-y-4">
				<section class="paper-card p-4 space-y-3">
					<div class="flex items-center justify-between gap-2">
						<div class="flex items-center gap-2 min-w-0">
							<Camera class="h-4 w-4 text-[#2563EB] dark:text-[#93C5FD] shrink-0" />
							<h2 class="text-[11px] font-bold uppercase tracking-[0.08em] truncate" style="color: var(--ink-muted);">
								Instagram Unified Login
							</h2>
						</div>
						<button
							type="button"
							onclick={() => detail && loadPreflight(detail.id)}
							class="btn-ghost p-1.5"
							aria-label="Cek ulang kesiapan Instagram"
							title="Cek ulang kesiapan Instagram"
						>
							<RefreshCw class="h-3.5 w-3.5 {loadingPreflight ? 'animate-spin' : ''}" />
						</button>
					</div>

					{#if preflight}
						<div class="flex flex-wrap items-center gap-1.5 text-[10.5px] font-bold">
							{#if preflight.has_active_connection}
								<span
									class="rounded-full px-2 py-0.5"
									style={preflight.connection_status === 'active'
										? 'background-color: var(--success-soft); color: var(--success);'
										: 'background-color: var(--danger-soft); color: var(--danger);'}
								>
									@{preflight.active_username ?? preflight.active_account_id}
								</span>
							{:else}
								<a
									href="/integrations/instagram"
									class="rounded-full px-2 py-0.5 underline"
									style="background-color: #FEF08A; color: #0F172A;"
								>
									Hubungkan IG →
								</a>
							{/if}

							<span
								class="rounded-full px-2 py-0.5"
								style={preflight.slide_count >= 1 && preflight.slide_count <= preflight.max_slides
									? 'background-color: var(--bg-subtle); color: var(--ink-primary);'
									: 'background-color: var(--danger-soft); color: var(--danger);'}
							>
								{preflight.slide_count} Slide {preflight.is_single_image ? '(Single)' : '(Carousel)'}
							</span>

							<span
								class="rounded-full px-2 py-0.5"
								style={preflight.non_jpeg_slide_ids.length === 0
									? 'background-color: var(--success-soft); color: var(--success);'
									: 'background-color: #FEF08A; color: #0F172A;'}
							>
								{preflight.non_jpeg_slide_ids.length === 0
									? 'JPEG OK'
									: `${preflight.non_jpeg_slide_ids.length} Non-JPEG`}
							</span>
						</div>

						{#if preflight.blocking_issues.length > 0}
							<ul class="space-y-1 text-[11px] rounded-lg border p-2.5" style="background-color: var(--danger-soft); border-color: var(--danger-border); color: var(--danger);">
								{#each preflight.blocking_issues as issue (issue)}
									<li class="leading-snug">• {issue}</li>
								{/each}
							</ul>
						{/if}

						{#if preflight.warnings.length > 0}
							<ul class="space-y-1 text-[11px] rounded-lg border border-[#FDE047] bg-[#FEF08A] text-[#0F172A] p-2.5">
								{#each preflight.warnings as warn (warn)}
									<li class="leading-snug">• {warn}</li>
								{/each}
							</ul>
						{/if}

						<div class="flex flex-col gap-2">
							{#if preflight.non_jpeg_slide_ids.length > 0}
								<button
									type="button"
									onclick={handleConvertAllToJpeg}
									disabled={convertingJpeg || saving}
									class="btn-ghost w-full justify-center text-xs"
								>
									<WandSparkles class="h-3.5 w-3.5 text-[#2563EB] dark:text-[#93C5FD]" />
									{convertingJpeg
										? 'Mengonversi ke JPEG...'
										: `Konversi ${preflight.non_jpeg_slide_ids.length} Slide ke JPEG (Siap IG)`}
								</button>
							{/if}

							{#if detail.status === 'ready' || detail.status === 'failed'}
								<button
									type="button"
									onclick={handlePublishNow}
									disabled={!preflight.ready_to_publish || publishingNow || convertingJpeg}
									class="btn-cobalt w-full justify-center text-xs"
								>
									<Send class="h-3.5 w-3.5" />
									{publishingNow ? 'Mempublikasikan ke Instagram...' : 'Publish ke Instagram'}
								</button>
							{:else if detail.status !== 'published'}
								<p class="text-[11px] text-center" style="color: var(--ink-muted);">
									Ubah status ke <strong>Ready</strong> untuk mengaktifkan publish langsung.
								</p>
							{/if}
						</div>
					{:else}
						<p class="text-xs" style="color: var(--ink-muted);">
							Memeriksa kesiapan Instagram API with Unified Login...
						</p>
					{/if}
				</section>

				<InstagramPreview
					slides={detail.slides}
					{caption}
					hashtags={liveHashtags}
					{aspectRatio}
					onRatioChange={(r) => (aspectRatio = r)}
				/>
			</div>
		</div>
	</div>
{/if}

{#if showDeleteConfirm && detail}
	<div class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-[#0F172A]/60 backdrop-blur-xs">
		<div class="paper-card max-w-md w-full p-6 space-y-4" role="dialog" aria-modal="true">
			<h2 class="text-lg font-extrabold" style="color: var(--ink-primary);">
				Hapus Carousel Permanen?
			</h2>
			<p class="text-sm" style="color: var(--ink-secondary);">
				<strong>{detail.title}</strong> beserta <strong>{detail.slides.length} file slide</strong> akan dihapus permanen dari SQLite dan Cloudflare R2 / storage. Kalau cuma mau menyembunyikan, pakai tombol <em>Archive</em>.
			</p>
			<div class="flex justify-end gap-2 pt-2">
				<button type="button" onclick={() => (showDeleteConfirm = false)} disabled={saving} class="btn-ghost">
					Batal
				</button>
				<button type="button" onclick={confirmHardDelete} class="btn-danger" disabled={saving}>
					<Trash2 class="h-4 w-4" />
					Ya, Hapus Permanen
				</button>
			</div>
		</div>
	</div>
{/if}
