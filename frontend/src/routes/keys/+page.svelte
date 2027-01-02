<script lang="ts">
	import { onMount } from 'svelte';
	import { api, getDisplayApiBaseUrl } from '#lib/api.ts';
	import { copyToClipboard, formatRelativeTime, formatShortDate } from '#lib/format.ts';
	import type { ApiKey, ApiScope } from '#lib/types.ts';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import {
		KeyRound,
		Plus,
		Copy,
		Check,
		Trash2,
		ShieldAlert,
		Terminal,
		EyeOff
	} from 'lucide-svelte';

	let keys = $state<ApiKey[]>([]);
	let loading = $state(true);
	let creating = $state(false);

	let keyName = $state('');
	let selectedScopes = $state<Record<ApiScope, boolean>>({
		'carousels:read': true,
		'carousels:write': true,
		'carousels:publish': false,
		'orders:read': false,
		'orders:write': false,
		'research:read': false,
		'research:write': false,
		'marketing:read': false,
		'marketing:write': false,
		'scout:read': false,
		'scout:write': false
	});
	let expiresInDays = $state<string | number | null>('');

	let newlyCreatedKey = $state<string | null>(null);
	let copiedNewKey = $state(false);

	type SnippetTab =
		| 'create'
		| 'ready'
		| 'claim'
		| 'ig_publish'
		| 'published'
		| 'failed'
		| 'orders'
		| 'scout'
		| 'research'
		| 'marketing';
	let activeSnippet = $state<SnippetTab>('create');
	let copiedSnippet = $state(false);

	const apiBase = $derived(getDisplayApiBaseUrl());
	const sampleToken = $derived(newlyCreatedKey ?? 'dfmt_live_YOUR_API_KEY');

	const snippetText = $derived(() => {
		switch (activeSnippet) {
			case 'create':
				return `curl -X POST "${apiBase}/api/v1/carousels" \\
  -H "Authorization: Bearer ${sampleToken}" \\
  -F "external_id=agent-run-001" \\
  -F "title=5 Kesalahan Format Laporan PKL" \\
  -F "caption=Simpan biar laporan PKL lu rapi & langsung ACC." \\
  -F 'hashtags=["#laporanpkl","#diformat","#mahasiswa"]' \\
  -F "category=tips pkl" \\
  -F "aspect_ratio=4:5" \\
  -F "status=in_review" \\
  -F "slides=@./slide-1.png" \\
  -F "slides=@./slide-2.png"`;
			case 'ready':
				return `curl -sS "${apiBase}/api/v1/carousels?status=ready&due_before=now&sort=scheduled_asc" \\
  -H "Authorization: Bearer ${sampleToken}" | jq`;
			case 'claim':
				return `curl -sS -X POST "${apiBase}/api/v1/carousels/claim-next" \\
  -H "Authorization: Bearer ${sampleToken}" \\
  -H "Content-Type: application/json" \\
  -d '{"only_due": true, "lease_seconds": 900}' | jq`;
			case 'ig_publish':
				return `# 1. Cek kesiapan Instagram API with Unified Login (wajib JPEG & HTTPS publik)
curl -sS "${apiBase}/api/v1/carousels/<CAROUSEL_ID>/instagram-preflight" \\
  -H "Authorization: Bearer ${sampleToken}" | jq

# 2. Publish langsung via backend (graph.facebook.com/v27.0)
curl -sS -X POST "${apiBase}/api/v1/carousels/<CAROUSEL_ID>/publish-now" \\
  -H "Authorization: Bearer ${sampleToken}" \\
  -H "Content-Type: application/json" \\
  -d '{"check_quota": true}' | jq`;
			case 'published':
				return `curl -sS -X POST "${apiBase}/api/v1/carousels/<CAROUSEL_ID>/published" \\
  -H "Authorization: Bearer ${sampleToken}" \\
  -H "Content-Type: application/json" \\
  -d '{"ig_post_id": "17999999999", "ig_permalink": "https://www.instagram.com/p/XXXX/"}'`;
			case 'failed':
				return `curl -sS -X POST "${apiBase}/api/v1/carousels/<CAROUSEL_ID>/failed" \\
  -H "Authorization: Bearer ${sampleToken}" \\
  -H "Content-Type: application/json" \\
  -d '{"error": "Instagram Graph API rate limit reached"}'`;
			case 'orders':
				return `# List orders & jalankan Agent 1 (Guideline + Quote)
curl -sS "${apiBase}/api/v1/orders?status=intake_pending" \\
  -H "Authorization: Bearer ${sampleToken}" | jq

curl -sS -X POST "${apiBase}/api/v1/orders/<ORDER_ID>/agents/extract-quote" \\
  -H "Authorization: Bearer ${sampleToken}" | jq`;
			case 'scout':
				return `# 1. Workers request Divisi Scout mencari profil perusahaan dari sebuah order
curl -sS -X POST "${apiBase}/api/v1/orders/<ORDER_ID>/scout-company" \\
  -H "Authorization: Bearer ${sampleToken}" \\
  -H "Content-Type: application/json" \\
  -d '{"company_name":"PT Nusantara Digital","location_hint":"Bandung","run_immediately":false}' | jq

# 2. Scout Agent claim request berikutnya secara atomik
curl -sS -X POST "${apiBase}/api/v1/scout/requests/claim-next" \\
  -H "Authorization: Bearer ${sampleToken}" \\
  -H "Content-Type: application/json" \\
  -d '{"lease_seconds":600}' | jq

# 3. Scout Agent kirim hasil terstruktur
curl -sS -X POST "${apiBase}/api/v1/scout/requests/<SCOUT_REQ_ID>/submit" \\
  -H "Authorization: Bearer ${sampleToken}" \\
  -H "Content-Type: application/json" \\
  -d '{"result_profile":{"official_name":"PT Nusantara Digital","address":"Jl. Asia Afrika No. 88","overview":"Perusahaan layanan digital."},"sources":[{"title":"Profil","url":"https://nusantaradigital.co.id"}]}' | jq

# 4. Workers baca & terapkan hasil ke catatan order (Source of Truth)
curl -sS -X POST "${apiBase}/api/v1/scout/requests/<SCOUT_REQ_ID>/apply-to-order" \\
  -H "Authorization: Bearer ${sampleToken}" | jq`;
			case 'research':
				return `# Kirim kartu ide riset baru (masuk ke Inbox Permission)
curl -sS -X POST "${apiBase}/api/v1/research" \\
  -H "Authorization: Bearer ${sampleToken}" \\
  -H "Content-Type: application/json" \\
  -d '{"idea_type":"before_after","title":"Margin 4-4-3-3 & Daftar Isi Otomatis","hook":"Sering revisi cuma gara-gara margin?"}'`;
			case 'marketing':
				return `# 1. Lihat live snapshot 7 hari & jadwal Divisi Marketing
curl -sS "${apiBase}/api/v1/marketing/overview" \\
  -H "Authorization: Bearer ${sampleToken}" | jq

# 2. Trigger laporan mingguan LLM (otomatis masuk Bell / Inbox Eksekutif)
curl -sS -X POST "${apiBase}/api/v1/marketing/reports/generate" \\
  -H "Authorization: Bearer ${sampleToken}" \\
  -H "Content-Type: application/json" \\
  -d '{"channel":"instagram","custom_focus":"Evaluasi saves carousel PKL & ide CTA","manual_metrics":{"reach":18400,"likes":642,"comments":48,"saves":215,"shares":84,"followers_total":12450,"followers_delta":185,"dm_inquiries":27},"notify_inbox":true}' | jq`;
		}
	});

	async function loadKeys() {
		loading = true;
		try {
			keys = await api.listApiKeys();
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memuat daftar API key');
		} finally {
			loading = false;
		}
	}

	async function handleCreateKey(e: SubmitEvent) {
		e.preventDefault();
		const scopes = (Object.entries(selectedScopes) as [ApiScope, boolean][])
			.filter(([, enabled]) => enabled)
			.map(([scope]) => scope);

		if (!keyName.trim()) {
			toast.error('Nama API key wajib diisi');
			return;
		}
		if (scopes.length === 0) {
			toast.error('Pilih minimal satu scope');
			return;
		}

		creating = true;
		try {
			const rawExpiry = String(expiresInDays ?? '').trim();
			const days = rawExpiry ? Number(rawExpiry) : null;
			const res = await api.createApiKey({
				name: keyName.trim(),
				scopes,
				expires_in_days: days && Number.isFinite(days) && days > 0 ? days : null
			});
			newlyCreatedKey = res.raw_key;
			copiedNewKey = false;
			keyName = '';
			expiresInDays = '';
			await loadKeys();
			toast.success(`API key "${res.api_key.name}" berhasil dibuat`);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal membuat API key');
		} finally {
			creating = false;
		}
	}

	async function handleRevoke(key: ApiKey) {
		try {
			await api.revokeApiKey(key.id);
			toast.success(`API key "${key.name}" dicabut`);
			await loadKeys();
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal mencabut API key');
		}
	}

	async function copyNewKey() {
		if (!newlyCreatedKey) return;
		if (await copyToClipboard(newlyCreatedKey)) {
			copiedNewKey = true;
			toast.success('API key disalin ke clipboard');
		}
	}

	async function copySnippet() {
		if (await copyToClipboard(snippetText())) {
			copiedSnippet = true;
			toast.success('Snippet curl disalin ke clipboard');
			setTimeout(() => (copiedSnippet = false), 1600);
		}
	}

	onMount(() => {
		loadKeys();
	});
</script>

<svelte:head>
	<title>Integrasi &amp; API Keys — diformat.id</title>
</svelte:head>

<div class="space-y-6">
	<div class="space-y-2.5">
		<span class="pill-label pill-cobalt">
			Integrasi · Bearer Auth &amp; Otomasi
		</span>
		<h1 class="text-3xl sm:text-4xl font-extrabold tracking-[-0.03em] leading-[1.1]" style="color: var(--ink-primary);">
			API Keys &amp; <span class="stabilo-mark">integrasi eksternal.</span>
		</h1>
		<p class="text-sm max-w-2xl leading-relaxed" style="color: var(--ink-muted);">
			Kelola token Bearer untuk menghubungkan bot/pekerja eksternal, n8n, atau scheduler auto-post dengan izin scope terpisah.
		</p>
	</div>

	<!-- One-Time Reveal Box (Dark Ink AGENT JSON SLOT style from Figma!) -->
	{#if newlyCreatedKey}
		<div class="rounded-2xl border border-[#334155] bg-[#0F172A] p-5 sm:p-6 space-y-3.5 text-white shadow-lg">
			<div class="flex items-start justify-between gap-3">
				<div class="flex items-start gap-3">
					<ShieldAlert class="h-5 w-5 shrink-0 mt-0.5 text-[#FEF08A]" />
					<div>
						<div class="flex flex-wrap items-center gap-2">
							<span class="rounded-full bg-[#FEF08A] text-[#0F172A] px-2.5 py-0.5 text-[10px] font-bold uppercase tracking-[0.08em]">
								Tampil Sekali
							</span>
							<h2 class="text-sm font-extrabold text-white">
								Salin API Key ini sekarang sebelum ditutup
							</h2>
						</div>
						<p class="text-xs mt-1 text-slate-300">
							Backend hanya menyimpan hash SHA-256. Setelah panel ini ditutup, nilai penuhnya tidak bisa ditampilkan lagi.
						</p>
					</div>
				</div>
				<button
					type="button"
					onclick={() => (newlyCreatedKey = null)}
					class="rounded-lg border border-[#334155] bg-[#1E293B] p-1.5 text-slate-300 hover:text-white cursor-pointer"
					aria-label="Sembunyikan"
				>
					<EyeOff class="h-4 w-4" />
				</button>
			</div>

			<div class="flex flex-col sm:flex-row gap-2.5">
				<code class="flex-1 rounded-xl border border-[#334155] bg-[#1E293B] px-3.5 py-2.5 font-mono text-xs sm:text-sm break-all select-all text-[#FEF08A]">
					{newlyCreatedKey}
				</code>
				<button type="button" onclick={copyNewKey} class="btn-cobalt shrink-0">
					{#if copiedNewKey}
						<Check class="h-4 w-4" />
						Disalin
					{:else}
						<Copy class="h-4 w-4" />
						Copy Token
					{/if}
				</button>
			</div>
		</div>
	{/if}

	<!-- Create Form + Key List -->
	<div class="grid grid-cols-1 lg:grid-cols-12 gap-6 items-start">
		<form onsubmit={handleCreateKey} class="paper-card lg:col-span-5 p-5 space-y-4">
			<div class="flex items-center gap-2">
				<KeyRound class="h-4 w-4 text-[#2563EB] dark:text-[#93C5FD]" />
				<h2 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
					Buat Key Baru
				</h2>
			</div>

			<div>
				<label for="key-name" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
					Nama Agent / Script *
				</label>
				<input id="key-name" type="text" class="archival-input" placeholder="Mis. n8n-carousel-generator" bind:value={keyName} required />
			</div>

			<fieldset class="space-y-2">
				<legend class="text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
					Scopes
				</legend>
				<label class="flex items-start gap-2.5 rounded-xl border p-2.5 cursor-pointer transition-colors hover:border-[#93C5FD]" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
					<input type="checkbox" class="mt-0.5 accent-[#2563EB]" bind:checked={selectedScopes['carousels:read']} />
					<div class="text-xs">
						<p class="font-mono font-bold" style="color: var(--ink-primary);">carousels:read</p>
						<p style="color: var(--ink-muted);">List, filter, detail carousel &amp; stats</p>
					</div>
				</label>
				<label class="flex items-start gap-2.5 rounded-xl border p-2.5 cursor-pointer transition-colors hover:border-[#93C5FD]" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
					<input type="checkbox" class="mt-0.5 accent-[#2563EB]" bind:checked={selectedScopes['carousels:write']} />
					<div class="text-xs">
						<p class="font-mono font-bold" style="color: var(--ink-primary);">carousels:write</p>
						<p style="color: var(--ink-muted);">POST draft/slide, PATCH edit, reorder, DELETE</p>
					</div>
				</label>
				<label class="flex items-start gap-2.5 rounded-xl border p-2.5 cursor-pointer transition-colors hover:border-[#93C5FD]" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
					<input type="checkbox" class="mt-0.5 accent-[#2563EB]" bind:checked={selectedScopes['carousels:publish']} />
					<div class="text-xs">
						<p class="font-mono font-bold" style="color: var(--ink-primary);">carousels:publish</p>
						<p style="color: var(--ink-muted);">claim-next, claim, release, published, failed</p>
					</div>
				</label>
				<label class="flex items-start gap-2.5 rounded-xl border p-2.5 cursor-pointer transition-colors hover:border-[#93C5FD]" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
					<input type="checkbox" class="mt-0.5 accent-[#2563EB]" bind:checked={selectedScopes['orders:read']} />
					<div class="text-xs">
						<p class="font-mono font-bold" style="color: var(--ink-primary);">orders:read</p>
						<p style="color: var(--ink-muted);">List order, detail, stats, download .docx</p>
					</div>
				</label>
				<label class="flex items-start gap-2.5 rounded-xl border p-2.5 cursor-pointer transition-colors hover:border-[#93C5FD]" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
					<input type="checkbox" class="mt-0.5 accent-[#2563EB]" bind:checked={selectedScopes['orders:write']} />
					<div class="text-xs">
						<p class="font-mono font-bold" style="color: var(--ink-primary);">orders:write</p>
						<p style="color: var(--ink-muted);">Create/PATCH order, run Agent 1–3 &amp; flywheel</p>
					</div>
				</label>
				<label class="flex items-start gap-2.5 rounded-xl border p-2.5 cursor-pointer transition-colors hover:border-[#93C5FD]" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
					<input type="checkbox" class="mt-0.5 accent-[#2563EB]" bind:checked={selectedScopes['research:read']} />
					<div class="text-xs">
						<p class="font-mono font-bold" style="color: var(--ink-primary);">research:read</p>
						<p style="color: var(--ink-muted);">Baca kartu ide Research &amp; Ide dan Inbox</p>
					</div>
				</label>
				<label class="flex items-start gap-2.5 rounded-xl border p-2.5 cursor-pointer transition-colors hover:border-[#93C5FD]" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
					<input type="checkbox" class="mt-0.5 accent-[#2563EB]" bind:checked={selectedScopes['research:write']} />
					<div class="text-xs">
						<p class="font-mono font-bold" style="color: var(--ink-primary);">research:write</p>
						<p style="color: var(--ink-muted);">Tambah/edit kartu ide &amp; promote ke Carousel</p>
					</div>
				</label>
				<label class="flex items-start gap-2.5 rounded-xl border p-2.5 cursor-pointer transition-colors hover:border-[#93C5FD]" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
					<input type="checkbox" class="mt-0.5 accent-[#2563EB]" bind:checked={selectedScopes['marketing:read']} />
					<div class="text-xs">
						<p class="font-mono font-bold" style="color: var(--ink-primary);">marketing:read</p>
						<p style="color: var(--ink-muted);">Baca overview &amp; arsip laporan mingguan Marketing</p>
					</div>
				</label>
				<label class="flex items-start gap-2.5 rounded-xl border p-2.5 cursor-pointer transition-colors hover:border-[#93C5FD]" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
					<input type="checkbox" class="mt-0.5 accent-[#2563EB]" bind:checked={selectedScopes['marketing:write']} />
					<div class="text-xs">
						<p class="font-mono font-bold" style="color: var(--ink-primary);">marketing:write</p>
						<p style="color: var(--ink-muted);">Generate laporan mingguan Marketing (LLM &amp; fallback)</p>
					</div>
				</label>
				<label class="flex items-start gap-2.5 rounded-xl border p-2.5 cursor-pointer transition-colors hover:border-[#93C5FD]" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
					<input type="checkbox" class="mt-0.5 accent-[#0284C7]" bind:checked={selectedScopes['scout:read']} />
					<div class="text-xs">
						<p class="font-mono font-bold" style="color: var(--ink-primary);">scout:read</p>
						<p style="color: var(--ink-muted);">Lihat statistik &amp; antrean Divisi Scout</p>
					</div>
				</label>
				<label class="flex items-start gap-2.5 rounded-xl border p-2.5 cursor-pointer transition-colors hover:border-[#93C5FD]" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
					<input type="checkbox" class="mt-0.5 accent-[#0284C7]" bind:checked={selectedScopes['scout:write']} />
					<div class="text-xs">
						<p class="font-mono font-bold" style="color: var(--ink-primary);">scout:write</p>
						<p style="color: var(--ink-muted);">Claim queue, run scrape, submit/fail hasil company</p>
					</div>
				</label>
			</fieldset>

			<div>
				<label for="key-expiry" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
					Kedaluwarsa dalam (hari, opsional)
				</label>
				<input id="key-expiry" type="number" min="1" class="archival-input" placeholder="Kosongkan = tidak kadaluwarsa" bind:value={expiresInDays} />
			</div>

			<button type="submit" class="btn-cobalt w-full" disabled={creating}>
				<Plus class="h-4 w-4" />
				{creating ? 'Membuat Key...' : 'Generate API Key'}
			</button>
		</form>

		<div class="paper-card lg:col-span-7 overflow-hidden">
			<div class="px-5 py-4 border-b flex items-center justify-between" style="border-color: var(--border-hairline);">
				<h2 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
					Daftar API Keys ({keys.length})
				</h2>
			</div>

			{#if loading}
				<div class="p-6 text-sm" style="color: var(--ink-muted);">Memuat daftar key...</div>
			{:else if keys.length === 0}
				<div class="p-8 text-center text-sm" style="color: var(--ink-muted);">
					Belum ada API key. Buat satu key di panel kiri untuk mulai menghubungkan agent.
				</div>
			{:else}
				<div class="overflow-x-auto">
					<table class="w-full text-left text-xs">
						<thead>
							<tr class="border-b uppercase tracking-[0.08em] text-[10.5px]" style="border-color: var(--border-hairline); color: var(--ink-muted); background-color: var(--bg-elevated);">
								<th class="px-4 py-2.5 font-bold">Nama &amp; Prefix</th>
								<th class="px-4 py-2.5 font-bold">Scopes</th>
								<th class="px-4 py-2.5 font-bold">Last Used</th>
								<th class="px-4 py-2.5 font-bold">Status</th>
								<th class="px-4 py-2.5 text-right font-bold">Aksi</th>
							</tr>
						</thead>
						<tbody class="divide-y" style="border-color: var(--border-hairline);">
							{#each keys as k (k.id)}
								<tr style="border-color: var(--border-hairline);">
									<td class="px-4 py-3">
										<p class="font-bold text-sm" style="color: var(--ink-primary);">{k.name}</p>
										<p class="font-mono text-[11px]" style="color: var(--ink-muted);">{k.key_prefix}••••</p>
									</td>
									<td class="px-4 py-3">
										<div class="flex flex-wrap gap-1">
											{#each k.scopes as s (s)}
												<span class="font-mono text-[10px] font-semibold px-1.5 py-0.5 rounded" style="background-color: var(--accent-soft); color: var(--accent-text);">
													{s}
												</span>
											{/each}
										</div>
									</td>
									<td class="px-4 py-3 whitespace-nowrap" style="color: var(--ink-secondary);" title={formatShortDate(k.last_used_at)}>
										{k.last_used_at ? formatRelativeTime(k.last_used_at) : 'Belum pernah'}
									</td>
									<td class="px-4 py-3 whitespace-nowrap">
										{#if k.revoked_at}
											<span class="rounded-full px-2 py-0.5 text-[10px] font-bold uppercase tracking-[0.06em] bg-[#FEF2F2] text-[#DC2626] border border-[#FECACA] dark:bg-red-500/20 dark:text-red-300 dark:border-red-400/30">
												Revoked
											</span>
										{:else}
											<span class="rounded-full px-2 py-0.5 text-[10px] font-bold uppercase tracking-[0.06em] bg-emerald-50 text-emerald-700 border border-emerald-200 dark:bg-emerald-500/20 dark:text-emerald-300 dark:border-emerald-400/30">
												Active
											</span>
										{/if}
									</td>
									<td class="px-4 py-3 text-right whitespace-nowrap">
										{#if !k.revoked_at}
											<button type="button" onclick={() => handleRevoke(k)} class="btn-danger text-[11px] py-1 px-2">
												<Trash2 class="h-3 w-3" />
												Revoke
											</button>
										{/if}
									</td>
								</tr>
							{/each}
						</tbody>
					</table>
				</div>
			{/if}
		</div>
	</div>

	<!-- Dark Ink Agent cURL Snippet Generator (mirrors Figma AGENT JSON SLOT blocks) -->
	<div class="rounded-2xl overflow-hidden border border-[#334155] bg-[#0F172A] shadow-lg">
		<div class="px-5 py-3.5 border-b border-[#334155] flex flex-wrap items-center justify-between gap-3">
			<div class="flex items-center gap-2.5">
				<Terminal class="h-4 w-4 text-[#93C5FD]" />
				<h2 class="text-[11px] font-bold uppercase tracking-[0.08em] text-[#93C5FD]">
					Agent cURL Snippet Generator
				</h2>
				<span class="hidden sm:inline-flex rounded-full bg-[#1E293B] border border-[#334155] px-2 py-0.5 text-[10px] font-bold uppercase tracking-[0.08em] text-[#FEF08A]">
					Auto-Fill
				</span>
			</div>
			<button
				type="button"
				onclick={copySnippet}
				class="inline-flex items-center gap-1.5 rounded-lg border border-[#334155] bg-[#1E293B] px-3 py-1.5 text-xs font-semibold text-white hover:bg-slate-700 transition cursor-pointer"
			>
				{#if copiedSnippet}
					<Check class="h-3.5 w-3.5 text-emerald-400" />
					Disalin
				{:else}
					<Copy class="h-3.5 w-3.5 text-[#93C5FD]" />
					Copy cURL
				{/if}
			</button>
		</div>

		<div class="px-5 pt-2 flex items-center gap-1 overflow-x-auto no-scrollbar border-b border-[#334155]">
			{#each [
				{ id: 'create', label: 'POST Carousel (Multipart)' },
				{ id: 'ready', label: 'GET Ready Queue' },
				{ id: 'claim', label: 'POST Claim Next' },
				{ id: 'ig_publish', label: 'IG Publish' },
				{ id: 'published', label: 'POST Published' },
				{ id: 'failed', label: 'POST Failed' },
				{ id: 'orders', label: 'Orders Agent 1' },
				{ id: 'scout', label: 'Scout Company' },
				{ id: 'research', label: 'POST Research Ide' },
				{ id: 'marketing', label: 'Marketing Weekly' }
			] as tab (tab.id)}
				<button
					type="button"
					onclick={() => (activeSnippet = tab.id as SnippetTab)}
					class="px-3 py-2.5 text-xs font-bold border-b-2 whitespace-nowrap cursor-pointer transition-colors {activeSnippet === tab.id
						? 'border-[#FEF08A] text-[#FEF08A]'
						: 'border-transparent text-slate-400 hover:text-slate-200'}"
				>
					{tab.label}
				</button>
			{/each}
		</div>

		<pre class="p-5 overflow-x-auto text-xs leading-relaxed bg-[#0F172A] text-slate-100 font-mono"><code>{snippetText()}</code></pre>
	</div>
</div>
