<script lang="ts">
	import type { AspectRatio, Slide } from '#lib/types.ts';
	import DiformatLogo from './DiformatLogo.svelte';
	import { copyToClipboard } from '#lib/format.ts';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import {
		ChevronLeft,
		ChevronRight,
		Heart,
		MessageCircle,
		Send,
		Bookmark,
		Copy,
		Check,
		Link2,
		ImageOff
	} from 'lucide-svelte';

	interface Props {
		slides: Slide[];
		caption: string;
		hashtags: string[];
		aspectRatio: AspectRatio;
		onRatioChange?: (ratio: AspectRatio) => void;
	}

	let { slides, caption, hashtags, aspectRatio, onRatioChange }: Props = $props();

	let activeIndex = $state(0);
	let copiedCaption = $state(false);
	let copiedUrls = $state(false);

	$effect(() => {
		if (slides.length === 0) {
			activeIndex = 0;
		} else if (activeIndex >= slides.length) {
			activeIndex = slides.length - 1;
		}
	});

	const currentSlide = $derived(slides[activeIndex] ?? null);
	const fullCaptionText = $derived(() => {
		const tags = hashtags.map((h) => (h.startsWith('#') ? h : `#${h}`)).join(' ');
		return [caption.trim(), tags].filter(Boolean).join('\n\n');
	});

	function prev() {
		if (slides.length <= 1) return;
		activeIndex = (activeIndex - 1 + slides.length) % slides.length;
	}

	function next() {
		if (slides.length <= 1) return;
		activeIndex = (activeIndex + 1) % slides.length;
	}

	async function handleCopyCaption() {
		const text = fullCaptionText();
		if (!text) return;
		const ok = await copyToClipboard(text);
		if (ok) {
			copiedCaption = true;
			toast.success('Caption + hashtags disalin ke clipboard');
			setTimeout(() => (copiedCaption = false), 1800);
		}
	}

	async function handleCopyUrls() {
		if (slides.length === 0) return;
		const urls = slides.map((s) => s.url).join('\n');
		const ok = await copyToClipboard(urls);
		if (ok) {
			copiedUrls = true;
			toast.success(`${slides.length} URL slide disalin`);
			setTimeout(() => (copiedUrls = false), 1800);
		}
	}
</script>

<div class="paper-card overflow-hidden">
	<!-- Card Header with ratio switcher -->
	<div
		class="flex items-center justify-between gap-3 px-4 py-3 border-b"
		style="border-color: var(--border-hairline); background-color: var(--bg-elevated);"
	>
		<div>
			<h2 class="text-xs font-bold uppercase tracking-wider" style="color: var(--ink-muted);">
				Instagram Preview
			</h2>
		</div>
		<div
			class="inline-flex rounded-lg p-0.5 border text-xs font-semibold"
			style="border-color: var(--border-hairline); background-color: var(--bg-subtle);"
		>
			<button
				type="button"
				onclick={() => onRatioChange?.('4:5')}
				class="px-2.5 py-1 rounded-md cursor-pointer transition-colors {aspectRatio === '4:5' ? 'bg-amber-500 text-gray-900 shadow-xs' : ''}"
				style={aspectRatio === '4:5' ? '' : 'color: var(--ink-secondary);'}
			>
				4:5
			</button>
			<button
				type="button"
				onclick={() => onRatioChange?.('1:1')}
				class="px-2.5 py-1 rounded-md cursor-pointer transition-colors {aspectRatio === '1:1' ? 'bg-amber-500 text-gray-900 shadow-xs' : ''}"
				style={aspectRatio === '1:1' ? '' : 'color: var(--ink-secondary);'}
			>
				1:1
			</button>
		</div>
	</div>

	<!-- Simulated Instagram Feed Post -->
	<div class="p-4">
		<div
			class="mx-auto max-w-[380px] rounded-xl border overflow-hidden"
			style="border-color: var(--border-hairline); background-color: var(--bg-surface);"
		>
			<!-- IG Post Header -->
			<div class="flex items-center justify-between px-3 py-2.5 border-b" style="border-color: var(--border-hairline);">
				<div class="flex items-center gap-2.5">
					<div
						class="h-8 w-8 rounded-full flex items-center justify-center border shrink-0 overflow-hidden"
						style="background-color: #FDFBF7; border-color: var(--border-hairline);"
					>
						<div class="scale-[0.52] origin-center">
							<DiformatLogo variant="mark" size="sm" />
						</div>
					</div>
					<div class="leading-tight">
						<p class="text-[13px] font-bold" style="color: var(--ink-primary);">diformat.id</p>
						<p class="text-[11px]" style="color: var(--ink-muted);">Archival Carousel Preview</p>
					</div>
				</div>
				<span class="font-mono text-[11px] font-medium" style="color: var(--ink-muted);">
					{aspectRatio}
				</span>
			</div>

			<!-- Slide Viewport -->
			<div
				class="relative w-full overflow-hidden flex items-center justify-center select-none"
				style="background-color: var(--bg-subtle); aspect-ratio: {aspectRatio === '4:5' ? '4 / 5' : '1 / 1'};"
			>
				{#if currentSlide}
					<img
						src={currentSlide.url}
						alt={currentSlide.alt_text || currentSlide.filename}
						class="w-full h-full object-cover"
					/>
					<span
						class="absolute top-2.5 right-2.5 rounded-full bg-gray-900/75 px-2.5 py-0.5 text-[11px] font-semibold text-white tabular-nums backdrop-blur-xs"
					>
						{activeIndex + 1} / {slides.length}
					</span>

					{#if slides.length > 1}
						<button
							type="button"
							onclick={prev}
							aria-label="Slide sebelumnya"
							class="absolute left-2 top-1/2 -translate-y-1/2 h-8 w-8 rounded-full bg-white/85 dark:bg-gray-900/80 text-gray-900 dark:text-white flex items-center justify-center shadow-md hover:scale-105 transition cursor-pointer"
						>
							<ChevronLeft class="h-4 w-4" />
						</button>
						<button
							type="button"
							onclick={next}
							aria-label="Slide berikutnya"
							class="absolute right-2 top-1/2 -translate-y-1/2 h-8 w-8 rounded-full bg-white/85 dark:bg-gray-900/80 text-gray-900 dark:text-white flex items-center justify-center shadow-md hover:scale-105 transition cursor-pointer"
						>
							<ChevronRight class="h-4 w-4" />
						</button>
					{/if}
				{:else}
					<div class="flex flex-col items-center gap-2 px-6 text-center" style="color: var(--ink-muted);">
						<ImageOff class="h-8 w-8 opacity-60" />
						<p class="text-xs font-medium">Belum ada slide diunggah</p>
					</div>
				{/if}
			</div>

			<!-- IG Action Icons + Dots -->
			<div class="px-3 pt-2.5 pb-1.5 flex items-center justify-between">
				<div class="flex items-center gap-3.5" style="color: var(--ink-primary);">
					<Heart class="h-[19px] w-[19px]" />
					<MessageCircle class="h-[19px] w-[19px]" />
					<Send class="h-[18px] w-[18px]" />
				</div>

				{#if slides.length > 1}
					<div class="flex items-center gap-1.5">
						{#each slides as s, i (s.id)}
							<button
								type="button"
								onclick={() => (activeIndex = i)}
								aria-label={`Lihat slide ${i + 1}`}
								class="h-1.5 rounded-full transition-all cursor-pointer {i === activeIndex ? 'w-3.5 bg-amber-500' : 'w-1.5 bg-gray-300 dark:bg-slate-600'}"
							></button>
						{/each}
					</div>
				{/if}

				<Bookmark class="h-[19px] w-[19px]" style="color: var(--ink-primary);" />
			</div>

			<!-- Rendered Caption + Hashtags -->
			<div class="px-3 pb-3.5 text-[13px] leading-relaxed">
				<p class="whitespace-pre-line break-words" style="color: var(--ink-primary);">
					<span class="font-bold mr-1">diformat.id</span>{caption.trim() || 'Belum ada caption.'}
				</p>
				{#if hashtags.length > 0}
					<p class="mt-2 break-words text-[12.5px] font-medium" style="color: var(--accent-text);">
						{hashtags.map((h) => (h.startsWith('#') ? h : `#${h}`)).join(' ')}
					</p>
				{/if}
			</div>
		</div>

		<!-- Quick Copy Actions -->
		<div class="mt-3.5 grid grid-cols-2 gap-2">
			<button
				type="button"
				onclick={handleCopyCaption}
				disabled={!fullCaptionText()}
				class="btn-ghost w-full text-xs py-2"
			>
				{#if copiedCaption}
					<Check class="h-3.5 w-3.5 text-emerald-500" />
					Tersalin
				{:else}
					<Copy class="h-3.5 w-3.5" />
					Copy Caption
				{/if}
			</button>
			<button
				type="button"
				onclick={handleCopyUrls}
				disabled={slides.length === 0}
				class="btn-ghost w-full text-xs py-2"
			>
				{#if copiedUrls}
					<Check class="h-3.5 w-3.5 text-emerald-500" />
					Tersalin
				{:else}
					<Link2 class="h-3.5 w-3.5" />
					Copy Slide URLs
				{/if}
			</button>
		</div>
	</div>
</div>
