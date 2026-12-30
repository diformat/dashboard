<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { api } from '#lib/api.ts';
	import { formatRelativeTime } from '#lib/format.ts';
	import { inbox } from '#lib/stores/inbox.svelte.ts';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import type { IdeaType, ResearchIdea } from '#lib/types.ts';
	import {
		ArrowRight,
		CheckCircle2,
		Lightbulb,
		Plus,
		ShieldCheck,
		Trash2,
		X,
		XCircle
	} from 'lucide-svelte';

	let ideas = $state<ResearchIdea[]>([]);
	let loading = $state(true);
	let statusFilter = $state<string>('all');
	let typeFilter = $state<string>('all');
	let busyId = $state<string | null>(null);

	let showCreateModal = $state(false);
	let creating = $state(false);
	let newType = $state<IdeaType>('before_after');
	let newTitle = $state('');
	let newHook = $state('');
	let newAngle = $state('');
	let newOutlineRaw = $state('');
	let newCategory = $state('tips laporan');

	async function loadIdeas() {
		loading = true;
		try {
			const res = await api.listResearchIdeas({
				status: statusFilter !== 'all' ? statusFilter : undefined,
				idea_type: typeFilter !== 'all' ? typeFilter : undefined
			});
			ideas = res.items;
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memuat Research & Ide');
		} finally {
			loading = false;
		}
	}

	async function handleCreate(e: SubmitEvent) {
		e.preventDefault();
		if (!newTitle.trim()) return;
		creating = true;
		try {
			await api.createResearchIdea({
				idea_type: newType,
				title: newTitle.trim(),
				hook: newHook.trim(),
				angle: newAngle.trim(),
				outline_points: newOutlineRaw
					.split('\n')
					.map((s) => s.trim())
					.filter(Boolean),
				target_category: newCategory.trim() || null
			});
			toast.success('Kartu ide ditambahkan & masuk ke Inbox Permission!');
			showCreateModal = false;
			newTitle = '';
			newHook = '';
			newAngle = '';
			newOutlineRaw = '';
			await Promise.all([loadIdeas(), inbox.refresh()]);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal membuat kartu ide');
		} finally {
			creating = false;
		}
	}

	async function setStatus(idea: ResearchIdea, status: 'approved' | 'rejected') {
		busyId = idea.id;
		try {
			await api.updateResearchIdea(idea.id, { status });
			toast.success(status === 'approved' ? 'Ide di-Approve!' : 'Ide ditolak');
			await Promise.all([loadIdeas(), inbox.refresh()]);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memperbarui ide');
		} finally {
			busyId = null;
		}
	}

	async function promoteToCarousel(idea: ResearchIdea) {
		busyId = idea.id;
		try {
			const carousel = await api.promoteResearchIdea(idea.id);
			toast.success(`Ide dipromosikan ke Draft Carousel "${carousel.title}"!`);
			await inbox.refresh();
			goto(`/carousels/${carousel.id}`);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal mempromosikan ide');
		} finally {
			busyId = null;
		}
	}

	async function removeIdea(idea: ResearchIdea) {
		busyId = idea.id;
		try {
			await api.deleteResearchIdea(idea.id);
			toast.success('Kartu ide dihapus');
			await Promise.all([loadIdeas(), inbox.refresh()]);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal menghapus ide');
		} finally {
			busyId = null;
		}
	}

	onMount(() => {
		loadIdeas();
	});
</script>

<svelte:head>
	<title>Researcher — diformat.id Executive Dashboard</title>
</svelte:head>

<div class="space-y-6">
	<div class="flex flex-col sm:flex-row sm:items-end justify-between gap-4">
		<div class="space-y-2">
			<span class="pill-label pill-cobalt">
				<Lightbulb class="h-3.5 w-3.5" />
				Divisi Researcher · Riset &amp; Studi Kasus
			</span>
			<h1 class="text-3xl sm:text-4xl font-extrabold tracking-[-0.03em] leading-[1.1]" style="color: var(--ink-primary);">
				Setoran ide dari <span class="stabilo-mark">Researcher.</span>
			</h1>
			<p class="text-sm max-w-2xl" style="color: var(--ink-muted);">
				Kumpulan studi kasus anonim (0% data pribadi) dan temuan tim Researcher yang siap kamu ACC dan teruskan ke tim Designer.
			</p>
		</div>
		<button type="button" onclick={() => (showCreateModal = true)} class="btn-cobalt shrink-0">
			<Plus class="h-4 w-4" />
			Ide Baru
		</button>
	</div>

	<!-- Filters -->
	<div class="paper-card p-3.5 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
		<div class="flex items-center gap-1.5 overflow-x-auto no-scrollbar">
			{#each [
				{ id: 'all', label: 'Semua' },
				{ id: 'pending', label: 'Pending' },
				{ id: 'approved', label: 'Approved' },
				{ id: 'promoted', label: 'Promoted' },
				{ id: 'rejected', label: 'Rejected' }
			] as st (st.id)}
				<button
					type="button"
					onclick={() => {
						statusFilter = st.id;
						loadIdeas();
					}}
					class="segmented-pill {statusFilter === st.id ? 'segmented-pill-active' : ''}"
				>
					{st.label}
				</button>
			{/each}
		</div>
		<select class="archival-input sm:w-44" bind:value={typeFilter} onchange={() => loadIdeas()}>
			<option value="all">Semua Tipe</option>
			<option value="before_after">Before–After</option>
			<option value="tutorial">Tutorial</option>
		</select>
	</div>

	{#if loading}
		<div class="paper-card p-8 text-center text-sm" style="color: var(--ink-muted);">
			Memuat kartu ide...
		</div>
	{:else if ideas.length === 0}
		<div class="paper-card p-10 text-center space-y-2">
			<Lightbulb class="h-8 w-8 mx-auto" style="color: var(--ink-muted);" />
			<h2 class="font-extrabold text-base" style="color: var(--ink-primary);">Belum ada kartu ide</h2>
			<p class="text-sm max-w-md mx-auto" style="color: var(--ink-muted);">
				Tandai sebuah order sebagai <strong>Selesai (ACC)</strong> lalu klik <em>Kirim ke Tim Riset</em>, atau tambahkan ide manual.
			</p>
		</div>
	{:else}
		<div class="grid grid-cols-1 md:grid-cols-2 gap-5">
			{#each ideas as idea (idea.id)}
				<article class="paper-card p-5 sm:p-6 flex flex-col justify-between gap-4">
					<div class="space-y-3">
						<div class="flex flex-wrap items-center justify-between gap-2">
							<div class="flex flex-wrap items-center gap-1.5">
								<span class="pill-label pill-cobalt text-[10px]">
									{idea.idea_type === 'before_after' ? 'BEFORE–AFTER' : 'TUTORIAL'}
								</span>
								{#if idea.source_type === 'order_flywheel'}
									<span class="inline-flex items-center gap-1 rounded-full bg-emerald-50 text-emerald-700 border border-emerald-200 dark:bg-emerald-500/20 dark:text-emerald-300 dark:border-emerald-400/30 px-2 py-0.5 text-[10px] font-bold">
										<ShieldCheck class="h-3 w-3" />
										Anonymized Case Study
									</span>
								{/if}
							</div>
							<span class="rounded-full px-2 py-0.5 text-[10px] font-bold uppercase" style="background-color: var(--bg-subtle); color: var(--ink-secondary);">
								{idea.status}
							</span>
						</div>

						<div class="space-y-1">
							<h2 class="text-lg font-extrabold leading-snug" style="color: var(--ink-primary);">
								{idea.title}
							</h2>
							{#if idea.hook}
								<p class="text-xs font-semibold italic" style="color: var(--accent-text);">
									Hook: “{idea.hook}”
								</p>
							{/if}
							{#if idea.angle}
								<p class="text-xs leading-relaxed" style="color: var(--ink-secondary);">
									{idea.angle}
								</p>
							{/if}
						</div>

						{#if idea.outline_points.length > 0}
							<ul class="list-disc list-inside text-xs space-y-0.5" style="color: var(--ink-muted);">
								{#each idea.outline_points as pt, idx (`pt-${idx}`)}
									<li>{pt}</li>
								{/each}
							</ul>
						{/if}

						{#if idea.anonymization_report}
							<div class="rounded-xl border p-2.5 text-[11px] flex items-start gap-2" style="background-color: var(--success-soft); border-color: var(--success-border); color: var(--success);">
								<ShieldCheck class="h-4 w-4 shrink-0 mt-0.5" />
								<p>
									<strong>PII Scrubbed ({idea.anonymization_report.replacements_count}x):</strong>
									{idea.anonymization_report.scrubbed_categories.join(', ') || 'nama, wa, nim, instansi'} —
									{idea.anonymization_report.notes}
								</p>
							</div>
						{/if}
					</div>

					<div class="pt-3 border-t flex flex-wrap items-center justify-between gap-2" style="border-color: var(--border-hairline);">
						<span class="text-[11px]" style="color: var(--ink-muted);">
							{formatRelativeTime(idea.created_at)}
						</span>

						<div class="flex flex-wrap items-center gap-1.5">
							{#if idea.status === 'pending'}
								<button type="button" disabled={busyId === idea.id} onclick={() => setStatus(idea, 'rejected')} class="btn-danger text-[11px] py-1 px-2.5">
									<XCircle class="h-3.5 w-3.5" />
									Reject
								</button>
								<button type="button" disabled={busyId === idea.id} onclick={() => setStatus(idea, 'approved')} class="btn-ghost text-[11px] py-1 px-2.5">
									<CheckCircle2 class="h-3.5 w-3.5 text-emerald-600" />
									Approve
								</button>
							{/if}

							{#if idea.promoted_carousel_id}
								<a href="/carousels/{idea.promoted_carousel_id}" class="btn-ghost text-[11px] py-1 px-2.5">
									Lihat Meja Designer
									<ArrowRight class="h-3 w-3" />
								</a>
							{:else if idea.status !== 'rejected'}
								<button type="button" disabled={busyId === idea.id} onclick={() => promoteToCarousel(idea)} class="btn-cobalt text-[11px] py-1.5 px-3">
									Teruskan ke Designer →
								</button>
							{/if}

							<button type="button" disabled={busyId === idea.id} onclick={() => removeIdea(idea)} class="btn-ghost p-1.5" aria-label="Hapus ide">
								<Trash2 class="h-3.5 w-3.5" style="color: var(--danger);" />
							</button>
						</div>
					</div>
				</article>
			{/each}
		</div>
	{/if}
</div>

{#if showCreateModal}
	<div class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-[#0F172A]/60 backdrop-blur-xs">
		<div class="paper-card w-full max-w-lg p-6 space-y-4" role="dialog" aria-modal="true">
			<div class="flex items-center justify-between">
				<h2 class="text-base font-extrabold" style="color: var(--ink-primary);">Tambah Kartu Ide Baru</h2>
				<button type="button" onclick={() => (showCreateModal = false)} class="btn-ghost p-1.5">
					<X class="h-4 w-4" />
				</button>
			</div>
			<form onsubmit={handleCreate} class="space-y-3">
				<div>
					<label for="idea-type" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">Tipe Konten</label>
					<select id="idea-type" class="archival-input" bind:value={newType}>
						<option value="before_after">Before–After</option>
						<option value="tutorial">Tutorial</option>
					</select>
				</div>
				<div>
					<label for="idea-title" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">Judul *</label>
					<input id="idea-title" type="text" class="archival-input" bind:value={newTitle} required />
				</div>
				<div>
					<label for="idea-hook" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">Hook Pembuka</label>
					<input id="idea-hook" type="text" class="archival-input" bind:value={newHook} />
				</div>
				<div>
					<label for="idea-angle" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">Angle / Inti Cerita</label>
					<textarea id="idea-angle" rows="2" class="archival-input" bind:value={newAngle}></textarea>
				</div>
				<div>
					<label for="idea-outline" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">Poin Slide (1 baris = 1 poin)</label>
					<textarea id="idea-outline" rows="3" class="archival-input" bind:value={newOutlineRaw}></textarea>
				</div>
				<div>
					<label for="idea-cat" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">Kategori</label>
					<input id="idea-cat" type="text" class="archival-input" bind:value={newCategory} />
				</div>
				<div class="flex justify-end gap-2 pt-2">
					<button type="button" onclick={() => (showCreateModal = false)} class="btn-ghost">Batal</button>
					<button type="submit" class="btn-cobalt" disabled={creating}>
						{creating ? 'Menyimpan...' : 'Simpan ke Inbox'}
					</button>
				</div>
			</form>
		</div>
	</div>
{/if}
