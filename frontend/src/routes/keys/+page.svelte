<script lang="ts">
	import { onMount } from 'svelte';
	import { api, getApiBaseUrl } from '#lib/api.ts';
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
		'carousels:publish': false
	});
	let expiresInDays = $state('');

	let newlyCreatedKey = $state<string | null>(null);
	let copiedNewKey = $state(false);

	type SnippetTab = 'create' | 'ready' | 'claim' | 'published' | 'failed';
	let activeSnippet = $state<SnippetTab>('create');
	let copiedSnippet = $state(false);

	const apiBase = $derived(getApiBaseUrl());
	const sampleToken = $derived(newlyCreatedKey ?? 'dfmt_live_YOUR_API_KEY');

	const snippetText = $derived(() => {
		switch (activeSnippet) {
			case 'create':
				return `curl -X POST "${apiBase}/api/v1/carousels" \\
  -H "Authorization: Bearer ${sampleToken}" \\
  -F "external_id=agent-run-001" \\
  -F "title=5 Tips Format Skripsi Rapi" \\
  -F "caption=Biar nggak revisi berulang di BAB 1." \\
  -F 'hashtags=["#skripsi","#diformat","#mahasiswa"]' \\
  -F "category=edukasi" \\
  -F "aspect_ratio=4:5" \\
  -F "status=draft" \\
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
			const days = expiresInDays.trim() ? Number(expiresInDays.trim()) : null;
			const res = await api.createApiKey({
				name: keyName.trim(),
				scopes,
				expires_in_days: days && days > 0 ? days : null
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
	<title>API Keys — diformat.id Dashboard</title>
</svelte:head>

<div class="space-y-6">
	<div>
		<h1 class="text-2xl sm:text-3xl font-extrabold tracking-[-0.025em]" style="color: var(--ink-primary);">
			API Keys & Integrasi Agent
		</h1>
		<p class="mt-1 text-sm" style="color: var(--ink-muted);">
			Buat Bearer API Key terpisah untuk setiap agent generator atau scheduler auto-post Instagram dengan scope granular.
		</p>
	</div>

	<!-- One-Time Reveal Box -->
	{#if newlyCreatedKey}
		<div
			class="paper-card p-5 border-2 space-y-3"
			style="border-color: var(--accent); background-color: var(--accent-soft);"
		>
			<div class="flex items-start justify-between gap-3">
				<div class="flex items-start gap-2.5">
					<ShieldAlert class="h-5 w-5 shrink-0 mt-0.5" style="color: var(--accent-text);" />
					<div>
						<h2 class="text-sm font-extrabold" style="color: var(--ink-primary);">
							Salin API Key ini sekarang — hanya ditampilkan sekali!
						</h2>
						<p class="text-xs mt-0.5" style="color: var(--ink-secondary);">
							Backend hanya menyimpan hash SHA-256. Setelah panel ini ditutup, nilai penuhnya tidak bisa dilihat lagi.
						</p>
					</div>
				</div>
				<button type="button" onclick={() => (newlyCreatedKey = null)} class="btn-ghost p-1.5" aria-label="Sembunyikan">
					<EyeOff class="h-4 w-4" />
				</button>
			</div>

			<div class="flex flex-col sm:flex-row gap-2">
				<code
					class="flex-1 rounded-xl border px-3.5 py-2.5 font-mono text-xs sm:text-sm break-all select-all"
					style="background-color: var(--bg-surface); border-color: var(--border-hairline); color: var(--ink-primary);"
				>
					{newlyCreatedKey}
				</code>
				<button type="button" onclick={copyNewKey} class="btn-amber shrink-0">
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
				<KeyRound class="h-4 w-4 text-amber-500" />
				<h2 class="text-sm font-extrabold uppercase tracking-wider" style="color: var(--ink-muted);">
					Buat Key Baru
				</h2>
			</div>

			<div>
				<label for="key-name" class="block text-xs font-bold uppercase tracking-wider mb-1" style="color: var(--ink-secondary);">
					Nama Agent / Script *
				</label>
				<input id="key-name" type="text" class="archival-input" placeholder="Mis. n8n-carousel-generator" bind:value={keyName} required />
			</div>

			<fieldset class="space-y-2">
				<legend class="text-xs font-bold uppercase tracking-wider mb-1" style="color: var(--ink-secondary);">
					Scopes
				</legend>
				<label class="flex items-start gap-2.5 rounded-lg border p-2.5 cursor-pointer" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
					<input type="checkbox" class="mt-0.5 accent-amber-500" bind:checked={selectedScopes['carousels:read']} />
					<div class="text-xs">
						<p class="font-mono font-bold" style="color: var(--ink-primary);">carousels:read</p>
						<p style="color: var(--ink-muted);">List, filter, detail carousel & stats</p>
					</div>
				</label>
				<label class="flex items-start gap-2.5 rounded-lg border p-2.5 cursor-pointer" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
					<input type="checkbox" class="mt-0.5 accent-amber-500" bind:checked={selectedScopes['carousels:write']} />
					<div class="text-xs">
						<p class="font-mono font-bold" style="color: var(--ink-primary);">carousels:write</p>
						<p style="color: var(--ink-muted);">POST draft/slide, PATCH edit, reorder, DELETE</p>
					</div>
				</label>
				<label class="flex items-start gap-2.5 rounded-lg border p-2.5 cursor-pointer" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
					<input type="checkbox" class="mt-0.5 accent-amber-500" bind:checked={selectedScopes['carousels:publish']} />
					<div class="text-xs">
						<p class="font-mono font-bold" style="color: var(--ink-primary);">carousels:publish</p>
						<p style="color: var(--ink-muted);">claim-next, claim, release, published, failed</p>
					</div>
				</label>
			</fieldset>

			<div>
				<label for="key-expiry" class="block text-xs font-bold uppercase tracking-wider mb-1" style="color: var(--ink-secondary);">
					Kedaluwarsa dalam (hari, opsional)
				</label>
				<input id="key-expiry" type="number" min="1" class="archival-input" placeholder="Kosongkan = tidak kadaluwarsa" bind:value={expiresInDays} />
			</div>

			<button type="submit" class="btn-amber w-full" disabled={creating}>
				<Plus class="h-4 w-4" />
				{creating ? 'Membuat Key...' : 'Generate API Key'}
			</button>
		</form>

		<div class="paper-card lg:col-span-7 overflow-hidden">
			<div class="px-5 py-4 border-b flex items-center justify-between" style="border-color: var(--border-hairline);">
				<h2 class="text-sm font-extrabold uppercase tracking-wider" style="color: var(--ink-muted);">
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
							<tr class="border-b uppercase tracking-wider text-[10.5px]" style="border-color: var(--border-hairline); color: var(--ink-muted); background-color: var(--bg-elevated);">
								<th class="px-4 py-2.5 font-bold">Nama & Prefix</th>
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
												<span class="font-mono text-[10px] px-1.5 py-0.5 rounded" style="background-color: var(--bg-subtle); color: var(--ink-secondary);">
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
											<span class="rounded-full px-2 py-0.5 text-[10px] font-bold uppercase bg-red-100 text-red-700 dark:bg-red-500/20 dark:text-red-300">
												Revoked
											</span>
										{:else}
											<span class="rounded-full px-2 py-0.5 text-[10px] font-bold uppercase bg-emerald-100 text-emerald-700 dark:bg-emerald-500/20 dark:text-emerald-300">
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

	<!-- Curl Snippet Generator -->
	<div class="paper-card overflow-hidden">
		<div class="px-5 py-3.5 border-b flex flex-wrap items-center justify-between gap-3" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
			<div class="flex items-center gap-2">
				<Terminal class="h-4 w-4 text-amber-500" />
				<h2 class="text-sm font-extrabold uppercase tracking-wider" style="color: var(--ink-muted);">
					Agent cURL Snippet Generator
				</h2>
			</div>
			<button type="button" onclick={copySnippet} class="btn-ghost text-xs py-1.5 px-3">
				{#if copiedSnippet}
					<Check class="h-3.5 w-3.5 text-emerald-500" />
					Disalin
				{:else}
					<Copy class="h-3.5 w-3.5" />
					Copy cURL
				{/if}
			</button>
		</div>

		<div class="px-5 pt-3 flex items-center gap-1 overflow-x-auto no-scrollbar border-b" style="border-color: var(--border-hairline);">
			{#each [
				{ id: 'create', label: 'POST Carousel (Multipart)' },
				{ id: 'ready', label: 'GET Ready Queue' },
				{ id: 'claim', label: 'POST Claim Next' },
				{ id: 'published', label: 'POST Published' },
				{ id: 'failed', label: 'POST Failed' }
			] as tab (tab.id)}
				<button
					type="button"
					onclick={() => (activeSnippet = tab.id as SnippetTab)}
					class="px-3 py-2 text-xs font-bold border-b-2 whitespace-nowrap cursor-pointer transition-colors"
					style={activeSnippet === tab.id
						? 'border-color: var(--accent); color: var(--ink-primary);'
						: 'border-color: transparent; color: var(--ink-muted);'}
				>
					{tab.label}
				</button>
			{/each}
		</div>

		<pre class="p-5 overflow-x-auto text-xs leading-relaxed bg-[#111827] text-slate-100 font-mono"><code>{snippetText()}</code></pre>
	</div>
</div>
