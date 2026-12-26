<script lang="ts">
	import { api } from '#lib/api.ts';
	import { normalizeHashtagsInput, parseTagInput } from '#lib/format.ts';
	import { convertBlobToJpegFile } from '#lib/imageConvert.ts';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import type { AspectRatio, CarouselDetail, CarouselStatus } from '#lib/types.ts';
	import { X, Upload, ImagePlus, Trash2, ArrowUp, ArrowDown } from 'lucide-svelte';

	interface Props {
		open: boolean;
		onClose: () => void;
		onCreated: (detail: CarouselDetail) => void;
	}

	let { open, onClose, onCreated }: Props = $props();

	let title = $state('');
	let caption = $state('');
	let hashtagsText = $state('#diformat');
	let category = $state('');
	let tagsText = $state('');
	let aspectRatio = $state<AspectRatio>('4:5');
	let status = $state<CarouselStatus>('draft');
	let scheduledLocal = $state('');
	let externalId = $state('');
	let notes = $state('');
	let autoConvertJpeg = $state(true);
	let selectedFiles = $state<{ id: string; file: File; previewUrl: string }[]>([]);
	let submitting = $state(false);
	let errorMsg = $state('');
	let dragging = $state(false);

	function addFiles(fileList: FileList | null) {
		if (!fileList) return;
		const next = [...selectedFiles];
		for (const file of Array.from(fileList)) {
			if (!['image/png', 'image/jpeg', 'image/webp'].includes(file.type)) {
				toast.error(`Format tidak didukung: ${file.name} (gunakan PNG/JPG/WebP)`);
				continue;
			}
			if (next.length >= 20) {
				toast.error('Maksimal 20 slide per carousel');
				break;
			}
			next.push({
				id: `${Date.now()}-${Math.random().toString(36).slice(2)}`,
				file,
				previewUrl: URL.createObjectURL(file)
			});
		}
		selectedFiles = next;
	}

	function removeFile(id: string) {
		const target = selectedFiles.find((f) => f.id === id);
		if (target) URL.revokeObjectURL(target.previewUrl);
		selectedFiles = selectedFiles.filter((f) => f.id !== id);
	}

	function moveFile(index: number, delta: number) {
		const targetIdx = index + delta;
		if (targetIdx < 0 || targetIdx >= selectedFiles.length) return;
		const copy = [...selectedFiles];
		const [item] = copy.splice(index, 1);
		copy.splice(targetIdx, 0, item);
		selectedFiles = copy;
	}

	function resetForm() {
		for (const f of selectedFiles) URL.revokeObjectURL(f.previewUrl);
		title = '';
		caption = '';
		hashtagsText = '#diformat';
		category = '';
		tagsText = '';
		aspectRatio = '4:5';
		status = 'draft';
		scheduledLocal = '';
		externalId = '';
		notes = '';
		autoConvertJpeg = true;
		selectedFiles = [];
		errorMsg = '';
	}

	function close() {
		if (submitting) return;
		resetForm();
		onClose();
	}

	async function handleSubmit(e: SubmitEvent) {
		e.preventDefault();
		errorMsg = '';
		if (!title.trim()) {
			errorMsg = 'Judul carousel wajib diisi.';
			return;
		}
		submitting = true;
		try {
			const fd = new FormData();
			fd.append('title', title.trim());
			fd.append('caption', caption);
			fd.append('hashtags', JSON.stringify(normalizeHashtagsInput(hashtagsText)));
			if (category.trim()) fd.append('category', category.trim());
			fd.append('tags', JSON.stringify(parseTagInput(tagsText)));
			fd.append('aspect_ratio', aspectRatio);
			fd.append('status', status);
			fd.append('notes', notes);
			if (externalId.trim()) fd.append('external_id', externalId.trim());
			if (scheduledLocal.trim()) {
				const dt = new Date(scheduledLocal);
				if (!Number.isNaN(dt.getTime())) {
					fd.append('scheduled_at', dt.toISOString());
				}
			}
			for (const entry of selectedFiles) {
				let fileToUpload = entry.file;
				if (autoConvertJpeg && entry.file.type !== 'image/jpeg') {
					fileToUpload = await convertBlobToJpegFile(entry.file, entry.file.name, 0.92);
				}
				fd.append('slides', fileToUpload);
			}

			const created = await api.createCarouselMultipart(fd);
			toast.success(`Carousel "${created.title}" berhasil dibuat`);
			resetForm();
			onCreated(created);
		} catch (err) {
			errorMsg = err instanceof Error ? err.message : 'Gagal membuat carousel';
		} finally {
			submitting = false;
		}
	}
</script>

{#if open}
	<div class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-[#0F172A]/60 backdrop-blur-xs">
		<div
			class="paper-card w-full max-w-2xl max-h-[92vh] overflow-y-auto"
			role="dialog"
			aria-modal="true"
			aria-labelledby="create-carousel-title"
		>
			<div
				class="sticky top-0 z-10 flex items-center justify-between px-6 py-4 border-b"
				style="background-color: var(--bg-surface); border-color: var(--border-hairline);"
			>
				<div>
					<h2 id="create-carousel-title" class="text-lg font-extrabold tracking-tight" style="color: var(--ink-primary);">
						Buat Carousel Baru
					</h2>
					<p class="text-xs" style="color: var(--ink-muted);">
						Upload multi-slide 1080×1350 (PNG/JPG/WebP, maks 20 slide) sekaligus metadata Instagram.
					</p>
				</div>
				<button type="button" onclick={close} class="btn-ghost p-2" aria-label="Tutup modal">
					<X class="h-4 w-4" />
				</button>
			</div>

			<form onsubmit={handleSubmit} class="p-6 space-y-4">
				{#if errorMsg}
					<div class="rounded-xl px-3.5 py-2.5 text-sm font-medium border" style="background-color: var(--danger-soft); color: var(--danger); border-color: var(--danger-border);">
						{errorMsg}
					</div>
				{/if}

				<div>
					<label for="new-title" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1.5" style="color: var(--ink-secondary);">
						Judul *
					</label>
					<input id="new-title" type="text" class="archival-input" placeholder="Mis. 5 Kesalahan Format Laporan PKL yang Bikin Dicoret" bind:value={title} required />
				</div>

				<div>
					<label for="new-caption" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1.5" style="color: var(--ink-secondary);">
						Caption Instagram
					</label>
					<textarea id="new-caption" rows="4" class="archival-input" placeholder="Tulis caption santai & suportif untuk diformat.id..." bind:value={caption}></textarea>
				</div>

				<div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
					<div>
						<label for="new-hashtags" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1.5" style="color: var(--ink-secondary);">
							Hashtags
						</label>
						<input id="new-hashtags" type="text" class="archival-input" placeholder="#laporanpkl #diformat #mahasiswa" bind:value={hashtagsText} />
					</div>
					<div>
						<label for="new-category" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1.5" style="color: var(--ink-secondary);">
							Kategori
						</label>
						<input id="new-category" type="text" class="archival-input" placeholder="tips pkl / before-after / lpj" bind:value={category} />
					</div>
				</div>

				<div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
					<div>
						<label for="new-ratio" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1.5" style="color: var(--ink-secondary);">
							Aspect Ratio
						</label>
						<select id="new-ratio" class="archival-input" bind:value={aspectRatio}>
							<option value="4:5">4:5 (Portrait)</option>
							<option value="1:1">1:1 (Square)</option>
						</select>
					</div>
					<div>
						<label for="new-status" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1.5" style="color: var(--ink-secondary);">
							Status Awal
						</label>
						<select id="new-status" class="archival-input" bind:value={status}>
							<option value="draft">Draft</option>
							<option value="in_review">In Review</option>
							<option value="ready">Ready</option>
						</select>
					</div>
					<div>
						<label for="new-schedule" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1.5" style="color: var(--ink-secondary);">
							Jadwal Posting
						</label>
						<input id="new-schedule" type="datetime-local" class="archival-input" bind:value={scheduledLocal} />
					</div>
				</div>

				<div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
					<div>
						<label for="new-tags" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1.5" style="color: var(--ink-secondary);">
							Tags (pisahkan koma)
						</label>
						<input id="new-tags" type="text" class="archival-input" placeholder="margin, romawi, daftar-isi" bind:value={tagsText} />
					</div>
					<div>
						<label for="new-external-id" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1.5" style="color: var(--ink-secondary);">
							External ID (opsional)
						</label>
						<input id="new-external-id" type="text" class="archival-input font-mono text-xs" placeholder="agent-run-2026-12-25-01" bind:value={externalId} />
					</div>
				</div>

				<!-- Slide Upload Dropzone -->
				<div>
					<span class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1.5" style="color: var(--ink-secondary);">
						File Slide ({selectedFiles.length}/20)
					</span>
					<label
						class="flex flex-col items-center justify-center gap-2 rounded-xl border-2 border-dashed px-4 py-6 cursor-pointer transition-colors {dragging ? 'border-[#2563EB] bg-[#EFF6FF] dark:bg-blue-500/10' : ''}"
						style={dragging ? '' : 'border-color: var(--border-strong); background-color: var(--bg-elevated);'}
						ondragover={(e) => { e.preventDefault(); dragging = true; }}
						ondragleave={() => (dragging = false)}
						ondrop={(e) => { e.preventDefault(); dragging = false; addFiles(e.dataTransfer?.files ?? null); }}
					>
						<input
							type="file"
							accept="image/png,image/jpeg,image/webp"
							multiple
							class="sr-only"
							onchange={(e) => { addFiles((e.currentTarget as HTMLInputElement).files); (e.currentTarget as HTMLInputElement).value = ''; }}
						/>
						<ImagePlus class="h-6 w-6 text-[#2563EB] dark:text-[#93C5FD]" />
						<p class="text-sm font-semibold" style="color: var(--ink-primary);">
							Klik atau tarik gambar slide ke sini
						</p>
						<p class="text-xs" style="color: var(--ink-muted);">
							PNG, JPG, atau WebP • maks 10 MB per slide
						</p>
					</label>

					<label class="mt-2.5 inline-flex items-center gap-2 text-xs cursor-pointer select-none" style="color: var(--ink-secondary);">
						<input
							type="checkbox"
							bind:checked={autoConvertJpeg}
							class="rounded border-[#94A3B8] accent-[#2563EB]"
						/>
						<span>Auto-konversi PNG/WebP → JPEG agar langsung siap publish Instagram API</span>
					</label>

					{#if selectedFiles.length > 0}
						<ul class="mt-3 space-y-2">
							{#each selectedFiles as entry, i (entry.id)}
								<li
									class="flex items-center gap-3 rounded-xl border p-2"
									style="border-color: var(--border-hairline); background-color: var(--bg-elevated);"
								>
									<span class="font-mono text-xs font-bold w-6 text-center tabular-nums" style="color: var(--accent-text);">
										{String(i + 1).padStart(2, '0')}
									</span>
									<img src={entry.previewUrl} alt={entry.file.name} class="h-11 w-9 rounded object-cover border shrink-0" style="border-color: var(--border-hairline);" />
									<div class="min-w-0 flex-1">
										<p class="text-xs font-semibold truncate" style="color: var(--ink-primary);">{entry.file.name}</p>
										<p class="text-[11px] font-mono" style="color: var(--ink-muted);">{Math.round(entry.file.size / 1024)} KB</p>
									</div>
									<div class="flex items-center gap-1">
										<button type="button" onclick={() => moveFile(i, -1)} disabled={i === 0} class="btn-ghost p-1.5" aria-label="Naikkan slide">
											<ArrowUp class="h-3.5 w-3.5" />
										</button>
										<button type="button" onclick={() => moveFile(i, 1)} disabled={i === selectedFiles.length - 1} class="btn-ghost p-1.5" aria-label="Turunkan slide">
											<ArrowDown class="h-3.5 w-3.5" />
										</button>
										<button type="button" onclick={() => removeFile(entry.id)} class="btn-danger p-1.5" aria-label="Hapus slide">
											<Trash2 class="h-3.5 w-3.5" />
										</button>
									</div>
								</li>
							{/each}
						</ul>
					{/if}
				</div>

				<div>
					<label for="new-notes" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1.5" style="color: var(--ink-secondary);">
						Catatan Internal
					</label>
					<textarea id="new-notes" rows="2" class="archival-input" placeholder="Brief singkat atau catatan revisi..." bind:value={notes}></textarea>
				</div>

				<div class="flex items-center justify-end gap-2.5 pt-3 border-t" style="border-color: var(--border-hairline);">
					<button type="button" onclick={close} class="btn-ghost" disabled={submitting}>
						Batal
					</button>
					<button type="submit" class="btn-cobalt" disabled={submitting}>
						<Upload class="h-4 w-4" />
						{submitting ? 'Mengunggah...' : 'Simpan Carousel'}
					</button>
				</div>
			</form>
		</div>
	</div>
{/if}
