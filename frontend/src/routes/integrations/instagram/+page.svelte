<script lang="ts">
	import { onMount } from 'svelte';
	import { api, getDisplayApiBaseUrl } from '#lib/api.ts';
	import { copyToClipboard, formatRelativeTime, formatShortDate } from '#lib/format.ts';
	import type {
		InstagramConfigSummary,
		InstagramConnection,
		InstagramStatusResponse
	} from '#lib/types.ts';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import {
		AlertTriangle,
		Camera,
		Check,
		CheckCircle2,
		ChevronDown,
		ChevronUp,
		Copy,
		ExternalLink,
		KeyRound,
		Lock,
		Plug,
		RefreshCw,
		ShieldCheck,
		Unlink,
		Webhook,
		XCircle
	} from 'lucide-svelte';

	let statusData = $state<InstagramStatusResponse | null>(null);
	let loading = $state(true);
	let startingOAuth = $state(false);
	let rerequest = $state(false);
	let showManualForm = $state(false);
	let manualToken = $state('');
	let manualConfigId = $state('');
	let connectingManual = $state(false);
	let busyConnId = $state<string | null>(null);
	let callbackNotice = $state<{ kind: string; message: string } | null>(null);
	let copiedKey = $state<string | null>(null);
	let disconnectTarget = $state<InstagramConnection | null>(null);

	let settingsOpen = $state(false);
	let settingsInitialized = $state(false);
	let savingConfig = $state(false);
	let regeneratingToken = $state(false);
	let cfgAppId = $state('');
	let cfgAppSecret = $state('');
	let cfgConfigId = $state('');
	let cfgRedirectUri = $state('');
	let cfgVerifyToken = $state('');
	let cfgFrontendBaseUrl = $state('');
	let frontendOriginHint = $state('');

	const apiBase = $derived(getDisplayApiBaseUrl());
	const callbackUrls = $derived([
		{
			key: 'oauth',
			label: 'OAuth Redirect URI (API setup with Unified login)',
			url:
				statusData?.config.oauth_redirect_uri ??
				`${apiBase}/api/v1/integrations/instagram/oauth/callback`
		},
		{
			key: 'webhook',
			label: 'Webhook Callback URL (Configure webhooks)',
			url: `${apiBase}/api/v1/webhooks/meta`
		},
		{
			key: 'deauth',
			label: 'Deauthorize Callback URL',
			url: `${apiBase}/api/v1/webhooks/meta/deauthorize`
		},
		{
			key: 'deletion',
			label: 'Data Deletion Request Callback URL',
			url: `${apiBase}/api/v1/webhooks/meta/data-deletion`
		}
	]);

	const activeConnection = $derived(
		statusData?.connections.find((c) => c.id === statusData?.active_connection_id) ?? null
	);
	const needsReconnect = $derived(
		Boolean(statusData?.connections.some((c) => c.status === 'reconnect_required'))
	);

	function syncConfigForm(cfg: InstagramConfigSummary) {
		cfgAppId = cfg.app_id ?? '';
		cfgConfigId = cfg.unified_login_config_id ?? '';
		cfgRedirectUri = cfg.oauth_redirect_uri ?? '';
		cfgVerifyToken = cfg.webhook_verify_token ?? '';
		cfgFrontendBaseUrl = cfg.frontend_base_url ?? '';
		if (!settingsInitialized) {
			settingsOpen = !cfg.configured;
			settingsInitialized = true;
		}
	}

	async function loadStatus(includeQuota = true) {
		loading = true;
		try {
			statusData = await api.getInstagramStatus(includeQuota);
			syncConfigForm(statusData.config);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memuat status Instagram Unified Login');
		} finally {
			loading = false;
		}
	}

	async function handleStartOAuth(forceRerequest = false) {
		startingOAuth = true;
		try {
			const returnUrl = `${window.location.origin}/integrations/instagram`;
			const res = await api.startInstagramOAuth({
				return_url: returnUrl,
				rerequest: forceRerequest || rerequest
			});
			window.location.assign(res.authorization_url);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memulai login Unified Login');
			startingOAuth = false;
		}
	}

	async function handleManualConnect(e: SubmitEvent) {
		e.preventDefault();
		if (!manualToken.trim()) {
			toast.error('System-user access token wajib diisi');
			return;
		}
		connectingManual = true;
		try {
			const res = await api.manualConnectInstagram({
				access_token: manualToken.trim(),
				config_id: manualConfigId.trim() || undefined
			});
			manualToken = '';
			showManualForm = false;
			toast.success(`${res.discovered_count} akun Instagram berhasil ditemukan & disimpan!`);
			await loadStatus(true);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal menghubungkan System-User Token');
		} finally {
			connectingManual = false;
		}
	}

	async function handleSelectAccount(conn: InstagramConnection) {
		busyConnId = conn.id;
		try {
			await api.selectInstagramAccount(conn.id);
			toast.success(`@${conn.username ?? conn.ig_account_id} dijadikan akun aktif.`);
			await loadStatus(true);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal mengganti akun aktif');
		} finally {
			busyConnId = null;
		}
	}

	async function handleVerify(conn: InstagramConnection) {
		busyConnId = conn.id;
		try {
			statusData = await api.verifyInstagramConnection(conn.id);
			syncConfigForm(statusData.config);
			toast.success(`Koneksi @${conn.username ?? conn.ig_account_id} terverifikasi!`);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Verifikasi koneksi gagal');
			await loadStatus(false);
		} finally {
			busyConnId = null;
		}
	}

	async function handleSubscribeWebhooks(conn: InstagramConnection) {
		busyConnId = conn.id;
		try {
			await api.subscribeInstagramWebhooks(conn.id);
			toast.success(`Webhook @${conn.username ?? conn.ig_account_id} aktif (comments, messages).`);
			await loadStatus(false);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal subscribe webhook akun');
		} finally {
			busyConnId = null;
		}
	}

	async function handleRegenerateVerifyToken() {
		regeneratingToken = true;
		try {
			const updated = await api.updateInstagramConfig({
				regenerate_webhook_verify_token: true
			});
			if (statusData) {
				statusData = { ...statusData, config: updated };
			}
			syncConfigForm(updated);
			toast.success('Verify Token baru berhasil dibuat & langsung aktif!');
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal membuat Verify Token baru');
		} finally {
			regeneratingToken = false;
		}
	}

	async function handleSaveConfig(e: SubmitEvent) {
		e.preventDefault();
		savingConfig = true;
		try {
			const payload: Record<string, string | boolean> = {
				app_id: cfgAppId.trim(),
				unified_login_config_id: cfgConfigId.trim(),
				oauth_redirect_uri: cfgRedirectUri.trim(),
				webhook_verify_token: cfgVerifyToken.trim(),
				frontend_base_url: cfgFrontendBaseUrl.trim()
			};
			if (cfgAppSecret.trim()) {
				payload.app_secret = cfgAppSecret.trim();
			}
			const updated = await api.updateInstagramConfig(payload);
			if (statusData) {
				statusData = { ...statusData, config: updated };
			}
			cfgAppSecret = '';
			syncConfigForm(updated);
			toast.success('Pengaturan Meta App & Webhook disimpan dan langsung aktif!');
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal menyimpan pengaturan Meta');
		} finally {
			savingConfig = false;
		}
	}

	function fillDefaultRedirectUri() {
		cfgRedirectUri = `${apiBase}/api/v1/integrations/instagram/oauth/callback`;
	}

	function openSettingsCard() {
		settingsOpen = true;
		setTimeout(() => {
			document.getElementById('meta-settings-card')?.scrollIntoView({ behavior: 'smooth', block: 'start' });
		}, 50);
	}

	async function confirmDisconnect() {
		if (!disconnectTarget) return;
		busyConnId = disconnectTarget.id;
		try {
			await api.deleteInstagramConnection(disconnectTarget.id);
			toast.success(
				`Akun @${disconnectTarget.username ?? disconnectTarget.ig_account_id} diputuskan.`
			);
			disconnectTarget = null;
			await loadStatus(true);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memutuskan akun');
		} finally {
			busyConnId = null;
		}
	}

	async function copyUrl(key: string, text: string, label = 'URL') {
		if (await copyToClipboard(text)) {
			copiedKey = key;
			toast.success(`${label} disalin ke clipboard`);
			setTimeout(() => {
				if (copiedKey === key) copiedKey = null;
			}, 2000);
		}
	}

	function quotaPercent(usage: number, total: number | null): number {
		if (!total || total <= 0) return 0;
		return Math.min(100, Math.round((usage / total) * 100));
	}

	onMount(() => {
		frontendOriginHint = window.location.origin;
		const params = new URLSearchParams(window.location.search);
		const igStatus = params.get('ig_status');
		const igMessage = params.get('ig_message');
		if (igStatus) {
			const msg = igMessage ?? igStatus;
			callbackNotice = { kind: igStatus, message: msg };
			if (igStatus === 'connected') toast.success(msg);
			else if (igStatus === 'error') toast.error(msg);
			window.history.replaceState({}, '', window.location.pathname);
		}
		loadStatus(true);
	});
</script>

<svelte:head>
	<title>Instagram Unified Login — diformat.id</title>
</svelte:head>

<div class="space-y-6">
	<!-- Header -->
	<div class="flex flex-col sm:flex-row sm:items-center justify-between gap-4">
		<div class="space-y-1">
			<div class="flex flex-wrap items-center gap-2">
				<span
					class="inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[10px] font-extrabold uppercase tracking-[0.06em]"
					style="background-color: var(--accent-soft); color: var(--accent-text);"
				>
					<Camera class="h-3 w-3" />
					Meta 2026 Standard
				</span>
				{#if statusData}
					<span
						class="font-mono text-[11px] px-2 py-0.5 rounded-md border"
						style="border-color: var(--border-hairline); background-color: var(--bg-subtle); color: var(--ink-secondary);"
					>
						{statusData.config.graph_host}/{statusData.config.graph_version}
					</span>
				{/if}
			</div>
			<h1 class="text-2xl font-extrabold tracking-[-0.025em]" style="color: var(--ink-primary);">
				Instagram API with Unified Login
			</h1>
			<p class="text-sm max-w-2xl" style="color: var(--ink-secondary);">
				Terhubung melalui Facebook Login for Business (<code class="font-mono text-xs">config_id</code>) dengan
				Business Integration System User Token — tanpa wajib Facebook Page, kompatibel penuh dengan aturan baru Meta Des 2026.
			</p>
		</div>

		<button type="button" onclick={() => loadStatus(true)} class="btn-ghost shrink-0" disabled={loading}>
			<RefreshCw class="h-4 w-4 {loading ? 'animate-spin' : ''}" />
			Refresh Status
		</button>
	</div>

	<!-- OAuth Callback Notice -->
	{#if callbackNotice}
		<div
			class="rounded-xl border px-4 py-3 flex items-start justify-between gap-3 text-sm"
			style={callbackNotice.kind === 'connected'
				? 'background-color: var(--success-soft); border-color: var(--success-border); color: var(--success);'
				: callbackNotice.kind === 'select_account' || callbackNotice.kind === 'no_accounts'
					? 'background-color: #FEF08A; border-color: #FDE047; color: #0F172A;'
					: 'background-color: var(--danger-soft); border-color: var(--danger-border); color: var(--danger);'}
		>
			<div class="flex items-start gap-2.5">
				{#if callbackNotice.kind === 'connected'}
					<CheckCircle2 class="h-4 w-4 shrink-0 mt-0.5" />
				{:else if callbackNotice.kind === 'error'}
					<XCircle class="h-4 w-4 shrink-0 mt-0.5" />
				{:else}
					<AlertTriangle class="h-4 w-4 shrink-0 mt-0.5" />
				{/if}
				<div>
					<p class="font-bold">
						{callbackNotice.kind === 'connected'
							? 'Koneksi Instagram Unified Login Berhasil'
							: callbackNotice.kind === 'select_account'
								? 'Pilih Akun Instagram Aktif'
								: callbackNotice.kind === 'no_accounts'
									? 'Belum Ada Akun Profesional Dibagikan'
									: callbackNotice.kind === 'cancelled'
										? 'Login Dibatalkan'
										: 'Koneksi OAuth Gagal'}
					</p>
					<p class="text-xs mt-0.5 opacity-90">{callbackNotice.message}</p>
				</div>
			</div>
			<button type="button" onclick={() => (callbackNotice = null)} class="text-xs font-bold underline shrink-0">
				Tutup
			</button>
		</div>
	{/if}

	<!-- Reconnect Required Alert -->
	{#if needsReconnect}
		<div
			class="rounded-xl border px-4 py-3 flex flex-col sm:flex-row sm:items-center justify-between gap-3"
			style="background-color: var(--danger-soft); border-color: var(--danger-border); color: var(--danger);"
		>
			<div class="flex items-start gap-2.5 text-sm">
				<AlertTriangle class="h-4 w-4 shrink-0 mt-0.5" />
				<div>
					<p class="font-bold">Ada koneksi akun yang perlu dihubungkan ulang</p>
					<p class="text-xs mt-0.5 opacity-90">
						Token System User tidak valid/dicabut atau akun berpindah Business Portfolio. Unified Login tidak memakai refresh token lama — silakan hubungkan ulang.
					</p>
				</div>
			</div>
			<button
				type="button"
				onclick={() => handleStartOAuth(true)}
				disabled={startingOAuth || !statusData?.config.configured}
				class="btn-cobalt text-xs shrink-0"
			>
				<Plug class="h-3.5 w-3.5" />
				Hubungkan Ulang
			</button>
		</div>
	{/if}

	<!-- Env Readiness Warning -->
	{#if statusData && !statusData.config.configured}
		<div class="rounded-xl border border-[#FDE047] bg-[#FEF08A] text-[#0F172A] px-4 py-3 flex flex-col sm:flex-row sm:items-center justify-between gap-3 text-sm">
			<div class="space-y-1.5">
				<div class="flex items-center gap-2 font-extrabold">
					<AlertTriangle class="h-4 w-4 shrink-0" />
					Konfigurasi OAuth Meta di Backend Belum Lengkap
				</div>
				<p class="text-xs opacity-90">
					Lengkapi variabel berikut langsung melalui form <strong>Pengaturan Kredensial Meta</strong> di bawah (tanpa edit <code class="font-mono font-bold">.env</code> atau restart server):
				</p>
				<div class="flex flex-wrap gap-1.5 pt-0.5">
					{#each statusData.config.missing_env_vars as envVar (envVar)}
						<code class="rounded bg-[#0F172A]/10 px-2 py-0.5 font-mono text-[11px] font-bold">{envVar}</code>
					{/each}
				</div>
			</div>
			<button
				type="button"
				onclick={openSettingsCard}
				class="rounded-lg bg-[#0F172A] text-white hover:bg-[#1E293B] px-3.5 py-2 text-xs font-bold shrink-0 cursor-pointer transition-colors"
			>
				Atur di Dashboard ↓
			</button>
		</div>
	{/if}

	<!-- Top Grid: Connect + Quota Summary -->
	<div class="grid grid-cols-1 lg:grid-cols-12 gap-5 items-start">
		<!-- Connect Card -->
		<section class="lg:col-span-7 paper-card p-5 space-y-4">
			<div class="flex flex-wrap items-center justify-between gap-2">
				<div>
					<h2 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
						Hubungkan Akun Instagram
					</h2>
					<p class="text-xs mt-0.5" style="color: var(--ink-secondary);">
						Satu tombol login mendukung masuk dengan akun <strong>Instagram</strong> maupun <strong>Facebook</strong>.
					</p>
				</div>
				{#if statusData?.config.configured}
					<span
						class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-extrabold uppercase"
						style="background-color: var(--success-soft); color: var(--success);"
					>
						<CheckCircle2 class="h-3 w-3" />
						OAuth Ready
					</span>
				{/if}
			</div>

			<div class="flex flex-col sm:flex-row sm:items-center gap-3">
				<button
					type="button"
					onclick={() => handleStartOAuth(false)}
					disabled={startingOAuth || !statusData?.config.configured}
					class="btn-cobalt"
				>
					<Plug class="h-4 w-4" />
					{startingOAuth ? 'Membuka Meta Dialog...' : 'Hubungkan via Unified Login'}
				</button>

				<label class="inline-flex items-center gap-2 text-xs cursor-pointer select-none" style="color: var(--ink-secondary);">
					<input type="checkbox" bind:checked={rerequest} class="rounded border-[#94A3B8] accent-[#2563EB]" />
					<span>Minta ulang izin (<code class="font-mono">rerequest</code>)</span>
				</label>
			</div>

			<p class="text-[11px] leading-relaxed" style="color: var(--ink-muted);">
				Token ditukar satu kali di server (<code class="font-mono">GET /oauth/access_token</code>), dienkripsi dengan
				<strong>AES-256-GCM</strong> di SQLite, dan tidak pernah dikirim ke browser. URL login memakai
				<code class="font-mono">config_id</code> tanpa parameter <code class="font-mono">scope</code> manual sesuai panduan Meta.
			</p>

			<div class="border-t pt-3" style="border-color: var(--border-hairline);">
				<button
					type="button"
					onclick={() => (showManualForm = !showManualForm)}
					class="text-xs font-bold hover:underline"
					style="color: var(--accent-text);"
				>
					{showManualForm
						? 'Tutup Mode Developer / Tester Token'
						: 'Mode Developer / Tester: Hubungkan via System-User Token →'}
				</button>

				{#if showManualForm}
					<form onsubmit={handleManualConnect} class="mt-3 space-y-3 rounded-xl border p-4" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
						<p class="text-[11px] leading-relaxed" style="color: var(--ink-secondary);">
							Cocok untuk pengujian Step 2 Meta Dashboard (<em>Generate access tokens</em>) sebelum domain HTTPS / App Review aktif. Server otomatis memanggil <code class="font-mono">/me</code> &amp; <code class="font-mono">/me/assigned_instagram_accounts</code>.
						</p>
						<div>
							<label for="manual-suat" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
								System-User Access Token (SUAT)
							</label>
							<input
								id="manual-suat"
								type="password"
								bind:value={manualToken}
								placeholder="EAAB..."
								class="archival-input font-mono text-xs"
								required
							/>
						</div>
						<div>
							<label for="manual-cfg-id" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
								Configuration ID (Opsional)
							</label>
							<input
								id="manual-cfg-id"
								type="text"
								bind:value={manualConfigId}
								placeholder="Contoh: 123456789012345"
								class="archival-input font-mono text-xs"
							/>
						</div>
						<div class="flex justify-end gap-2">
							<button type="button" onclick={() => (showManualForm = false)} class="btn-ghost text-xs">
								Batal
							</button>
							<button type="submit" disabled={connectingManual} class="btn-cobalt text-xs">
								{connectingManual ? 'Memverifikasi...' : 'Temukan & Simpan Akun'}
							</button>
						</div>
					</form>
				{/if}
			</div>
		</section>

		<!-- Active Quota & Specs Card -->
		<section class="lg:col-span-5 paper-card p-5 space-y-4">
			<div class="flex items-center justify-between gap-2">
				<h2 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
					Kuota Publish &amp; Spec API
				</h2>
				<ShieldCheck class="h-4 w-4 text-[#2563EB] dark:text-[#93C5FD]" />
			</div>

			{#if activeConnection && statusData?.quota}
				<div class="space-y-2">
					<div class="flex items-baseline justify-between gap-2">
						<p class="text-xs font-bold" style="color: var(--ink-primary);">
							Akun Aktif: @{activeConnection.username ?? activeConnection.ig_account_id}
						</p>
						<span class="font-mono text-xs font-extrabold tabular-nums" style="color: var(--accent-text);">
							{statusData.quota.quota_usage} / {statusData.quota.quota_total ?? '—'}
						</span>
					</div>
					<div class="h-2 w-full rounded-full overflow-hidden" style="background-color: var(--bg-subtle);">
						<div
							class="h-full rounded-full transition-all"
							style="width: {quotaPercent(statusData.quota.quota_usage, statusData.quota.quota_total)}%; background-color: #2563EB;"
						></div>
					</div>
					<p class="text-[11px]" style="color: var(--ink-muted);">
						Sisa kuota 24 jam: <strong>{statusData.quota.remaining ?? '—'}</strong> post (1 carousel dihitung 1 post) • dicek {formatRelativeTime(statusData.quota.checked_at)}.
					</p>
				</div>
			{:else if statusData?.quota_error}
				<div class="rounded-lg border px-3 py-2 text-xs" style="background-color: var(--danger-soft); border-color: var(--danger-border); color: var(--danger);">
					{statusData.quota_error}
				</div>
			{:else}
				<p class="text-xs" style="color: var(--ink-muted);">
					Hubungkan akun Instagram untuk melihat kuota <code class="font-mono">content_publishing_limit</code> langsung dari Meta.
				</p>
			{/if}

			<div class="grid grid-cols-2 gap-2.5 pt-2 border-t text-xs" style="border-color: var(--border-hairline);">
				<div class="rounded-lg p-2.5" style="background-color: var(--bg-elevated);">
					<p class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Format Gambar</p>
					<p class="font-extrabold mt-0.5" style="color: var(--ink-primary);">JPEG Wajib (≤ 8 MB)</p>
				</div>
				<div class="rounded-lg p-2.5" style="background-color: var(--bg-elevated);">
					<p class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">Item Carousel</p>
					<p class="font-extrabold mt-0.5" style="color: var(--ink-primary);">1–20 Slide • Caption ≤ 2200</p>
				</div>
			</div>
		</section>
	</div>

	<!-- Connected Accounts -->
	<section class="paper-card p-5 space-y-4">
		<div class="flex items-center justify-between gap-2">
			<h2 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
				Akun Instagram Terhubung ({statusData?.connections.length ?? 0})
			</h2>
		</div>

		{#if loading && !statusData}
			<div class="py-8 text-center text-sm" style="color: var(--ink-muted);">
				Memuat daftar koneksi Instagram...
			</div>
		{:else if !statusData || statusData.connections.length === 0}
			<div class="rounded-xl border border-dashed py-10 px-4 text-center space-y-1.5" style="border-color: var(--border-strong);">
				<Camera class="h-7 w-7 mx-auto opacity-50" style="color: var(--ink-muted);" />
				<p class="text-sm font-bold" style="color: var(--ink-primary);">
					Belum ada akun Instagram yang terhubung
				</p>
				<p class="text-xs max-w-md mx-auto" style="color: var(--ink-muted);">
					Gunakan tombol <strong>Hubungkan via Unified Login</strong> di atas, atau paste System-User Access Token dari Meta App Dashboard.
				</p>
			</div>
		{:else}
			<div class="grid grid-cols-1 xl:grid-cols-2 gap-4">
				{#each statusData.connections as conn (conn.id)}
					<article
						class="rounded-xl border p-4 space-y-3"
						style="background-color: var(--bg-elevated); border-color: {conn.is_active ? '#2563EB' : 'var(--border-hairline)'};"
					>
						<div class="flex items-start justify-between gap-3">
							<div class="flex items-center gap-3 min-w-0">
								{#if conn.profile_picture_url}
									<img
										src={conn.profile_picture_url}
										alt={conn.username ?? conn.ig_account_id}
										class="h-11 w-11 rounded-full object-cover border shrink-0"
										style="border-color: var(--border-hairline);"
									/>
								{:else}
									<div
										class="h-11 w-11 rounded-full flex items-center justify-center shrink-0 font-extrabold text-sm"
										style="background-color: var(--accent-soft); color: var(--accent-text);"
									>
										{(conn.username ?? 'IG').slice(0, 2).toUpperCase()}
									</div>
								{/if}
								<div class="min-w-0">
									<div class="flex flex-wrap items-center gap-1.5">
										<p class="text-sm font-extrabold truncate" style="color: var(--ink-primary);">
											@{conn.username ?? conn.ig_account_id}
										</p>
										{#if conn.is_active}
											<span class="rounded-full bg-[#2563EB] text-white px-2 py-0.5 text-[9.5px] font-extrabold uppercase">
												Aktif
											</span>
										{/if}
										<span
											class="rounded-full px-2 py-0.5 text-[9.5px] font-extrabold uppercase"
											style={conn.status === 'active'
												? 'background-color: var(--success-soft); color: var(--success);'
												: 'background-color: var(--danger-soft); color: var(--danger);'}
										>
											{conn.status === 'active' ? 'Terhubung' : 'Perlu Reconnect'}
										</span>
									</div>
									{#if conn.name}
										<p class="text-xs truncate" style="color: var(--ink-secondary);">{conn.name}</p>
									{/if}
									<p class="font-mono text-[10.5px] truncate mt-0.5" style="color: var(--ink-muted);">
										IG ID: {conn.ig_account_id}
										{#if conn.followers_count !== null}
											• {conn.followers_count.toLocaleString('id-ID')} followers
										{/if}
										{#if conn.media_count !== null}
											• {conn.media_count.toLocaleString('id-ID')} posts
										{/if}
									</p>
								</div>
							</div>
						</div>

						{#if conn.last_error}
							<div class="rounded-lg border px-3 py-2 text-[11px] font-mono" style="background-color: var(--danger-soft); border-color: var(--danger-border); color: var(--danger);">
								{conn.last_error}
							</div>
						{/if}

						<div class="grid grid-cols-1 sm:grid-cols-2 gap-2 text-[11px]" style="color: var(--ink-secondary);">
							<div class="truncate">
								<span style="color: var(--ink-muted);">Business ID:</span>
								<code class="font-mono">{conn.client_business_id ?? '—'}</code>
							</div>
							<div class="truncate">
								<span style="color: var(--ink-muted);">Config ID:</span>
								<code class="font-mono">{conn.config_id ?? '—'}</code>
							</div>
							<div>
								<span style="color: var(--ink-muted);">Webhook:</span>
								{#if conn.webhook_subscribed}
									<span class="font-bold text-emerald-600 dark:text-emerald-400">
										Aktif ({conn.webhook_fields.join(', ')})
									</span>
								{:else}
									<span>Belum disubscribe</span>
								{/if}
							</div>
							<div>
								<span style="color: var(--ink-muted);">Diverifikasi:</span>
								<span>{conn.last_verified_at ? formatRelativeTime(conn.last_verified_at) : '—'}</span>
							</div>
						</div>

						<div class="space-y-1.5">
							<div class="flex items-center gap-1.5">
								<span class="text-[10px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-muted);">
									Permissions
								</span>
								<span
									class="rounded px-1.5 py-0.5 text-[9.5px] font-bold uppercase"
									style="background-color: var(--bg-subtle); color: var(--ink-secondary);"
								>
									{conn.permissions_source === 'observed' ? 'Observed' : 'Config'}
								</span>
							</div>
							<div class="flex flex-wrap gap-1.5">
								{#each conn.granted_scopes as scope (scope)}
									<code
										class="rounded-md border px-2 py-0.5 font-mono text-[10.5px]"
										style="border-color: var(--border-hairline); background-color: var(--bg-surface); color: var(--ink-primary);"
									>
										{scope}
									</code>
								{/each}
							</div>
						</div>

						<div class="flex flex-wrap items-center justify-end gap-2 pt-2 border-t" style="border-color: var(--border-hairline);">
							{#if !conn.is_active && conn.status === 'active'}
								<button
									type="button"
									disabled={busyConnId === conn.id}
									onclick={() => handleSelectAccount(conn)}
									class="btn-cobalt text-xs py-1.5 px-3"
								>
									Jadikan Aktif
								</button>
							{/if}
							<button
								type="button"
								disabled={busyConnId === conn.id}
								onclick={() => handleVerify(conn)}
								class="btn-ghost text-xs py-1.5 px-3"
							>
								<RefreshCw class="h-3.5 w-3.5 {busyConnId === conn.id ? 'animate-spin' : ''}" />
								Verifikasi
							</button>
							<button
								type="button"
								disabled={busyConnId === conn.id}
								onclick={() => handleSubscribeWebhooks(conn)}
								class="btn-ghost text-xs py-1.5 px-3"
							>
								<Webhook class="h-3.5 w-3.5" />
								Subscribe Webhook
							</button>
							<button
								type="button"
								disabled={busyConnId === conn.id}
								onclick={() => (disconnectTarget = conn)}
								class="btn-danger text-xs py-1.5 px-3"
							>
								<Unlink class="h-3.5 w-3.5" />
								Putuskan
							</button>
						</div>
					</article>
				{/each}
			</div>
		{/if}
	</section>

	<!-- Meta App Dashboard Setup & Callback URLs -->
	<div class="grid grid-cols-1 lg:grid-cols-12 gap-5 items-start">
		<section class="lg:col-span-7 paper-card p-5 space-y-3.5">
			<h2 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
				Callback URLs &amp; Verify Token untuk Meta App Dashboard
			</h2>
			<div class="space-y-2.5">
				{#each callbackUrls as item (item.key)}
					<div class="space-y-1">
						<p class="text-[11px] font-bold" style="color: var(--ink-secondary);">{item.label}</p>
						<div class="flex items-center gap-2">
							<code
								class="flex-1 min-w-0 truncate rounded-lg border px-3 py-2 font-mono text-[11px]"
								style="border-color: var(--border-hairline); background-color: var(--bg-elevated); color: var(--ink-primary);"
							>
								{item.url}
							</code>
							<button
								type="button"
								onclick={() => copyUrl(item.key, item.url)}
								class="btn-ghost text-xs py-2 px-3 shrink-0"
							>
								{#if copiedKey === item.key}
									<Check class="h-3.5 w-3.5 text-emerald-500" />
								{:else}
									<Copy class="h-3.5 w-3.5" />
								{/if}
								Salin
							</button>
						</div>
					</div>
				{/each}
			</div>

			<!-- Dedicated Webhook Verify Token box -->
			<div
				class="rounded-xl border p-3.5 space-y-2"
				style="border-color: #2563EB40; background-color: var(--accent-soft);"
			>
				<div class="flex flex-wrap items-center justify-between gap-2">
					<div class="flex items-center gap-1.5">
						<KeyRound class="h-3.5 w-3.5" style="color: var(--accent-text);" />
						<p class="text-[11px] font-extrabold uppercase tracking-[0.06em]" style="color: var(--accent-text);">
							Webhook Verify Token (Step 3: Configure webhooks)
						</p>
					</div>
					{#if statusData?.config.webhook_verify_token}
						<span
							class="rounded-full px-2 py-0.5 text-[9.5px] font-extrabold uppercase"
							style="background-color: var(--success-soft); color: var(--success);"
						>
							Aktif &amp; Siap Dipakai
						</span>
					{/if}
				</div>
				<div class="flex flex-wrap sm:flex-nowrap items-center gap-2">
					<code
						class="flex-1 min-w-0 truncate select-all rounded-lg border px-3 py-2 font-mono text-xs font-bold"
						style="border-color: var(--border-strong); background-color: var(--bg-surface); color: var(--ink-primary);"
					>
						{statusData?.config.webhook_verify_token ?? (loading ? 'Memuat token...' : 'Belum tersedia')}
					</code>
					<button
						type="button"
						disabled={!statusData?.config.webhook_verify_token}
						onclick={() => {
							const tok = statusData?.config.webhook_verify_token;
							if (tok) copyUrl('verify_token', tok, 'Verify Token');
						}}
						class="btn-cobalt text-xs py-2 px-3 shrink-0"
					>
						{#if copiedKey === 'verify_token'}
							<Check class="h-3.5 w-3.5" />
							Disalin
						{:else}
							<Copy class="h-3.5 w-3.5" />
							Salin
						{/if}
					</button>
					<button
						type="button"
						disabled={regeneratingToken}
						onclick={handleRegenerateVerifyToken}
						class="btn-ghost text-xs py-2 px-3 shrink-0"
					>
						<RefreshCw class="h-3.5 w-3.5 {regeneratingToken ? 'animate-spin' : ''}" />
						{regeneratingToken ? 'Membuat...' : 'Generate Baru'}
					</button>
				</div>
				<p class="text-[11px] leading-relaxed" style="color: var(--ink-secondary);">
					Tempel token ini ke kolom <strong>Verify token</strong> di Meta App Dashboard → <em>3. Configure webhooks</em>, lalu klik <strong>Verify and save</strong>.
				</p>
			</div>
		</section>

		<section class="lg:col-span-5 paper-card p-5 space-y-3">
			<div class="flex items-center justify-between gap-2">
				<h2 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
					Checklist Setup Unified Login
				</h2>
				<a
					href="https://developers.facebook.com/documentation/instagram-platform/instagram-api-with-unified-login/get-started"
					target="_blank"
					rel="noopener noreferrer"
					class="inline-flex items-center gap-1 text-[11px] font-bold hover:underline"
					style="color: var(--accent-text);"
				>
					Docs Meta <ExternalLink class="h-3 w-3" />
				</a>
			</div>
			<ol class="space-y-2 text-xs leading-relaxed list-decimal list-inside" style="color: var(--ink-secondary);">
				<li>Pastikan Meta App dimiliki oleh <strong>Business Portfolio</strong> dengan use case <em>Manage messaging &amp; content on Instagram</em>.</li>
				<li>Buka <strong>Customize → API setup with Unified login</strong> lalu buat Facebook Login for Business configuration (berlabel <em>Instagram Login Compatible</em>).</li>
				<li>Aktifkan izin minimal <code class="font-mono">instagram_basic</code> dan <code class="font-mono">instagram_content_publish</code>; pilih <strong>System-user access token</strong>.</li>
				<li>Salin <strong>Webhook Verify Token</strong> &amp; <strong>Callback URLs</strong> di kiri ke Meta App Dashboard, lalu simpan <code class="font-mono">META_APP_ID</code>, <code class="font-mono">META_APP_SECRET</code>, dan <code class="font-mono">META_UNIFIED_LOGIN_CONFIG_ID</code> di form pengaturan di bawah.</li>
				<li>Saat Development mode, undang akun Instagram profesional sebagai <strong>Instagram Tester</strong> (terima undangan dari Settings → Website permissions → Tester Invites).</li>
			</ol>
		</section>
	</div>

	<!-- Collapsible DB-backed Meta App Credentials Form -->
	<section id="meta-settings-card" class="paper-card overflow-hidden">
		<button
			type="button"
			onclick={() => (settingsOpen = !settingsOpen)}
			class="w-full px-5 py-4 flex items-center justify-between gap-3 text-left cursor-pointer transition-colors hover:bg-black/[0.02] dark:hover:bg-white/[0.02]"
		>
			<div class="flex flex-wrap items-center gap-2 min-w-0">
				<Lock class="h-4 w-4 shrink-0 text-[#2563EB] dark:text-[#93C5FD]" />
				<h2 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-primary);">
					Pengaturan Kredensial Meta App &amp; Webhook (Simpan di Server)
				</h2>
				{#if statusData?.config.has_db_overrides}
					<span
						class="rounded-full px-2 py-0.5 text-[9.5px] font-extrabold uppercase"
						style="background-color: var(--accent-soft); color: var(--accent-text);"
					>
						Tersimpan di DB
					</span>
				{:else}
					<span
						class="rounded-full px-2 py-0.5 text-[9.5px] font-extrabold uppercase"
						style="background-color: var(--bg-subtle); color: var(--ink-secondary);"
					>
						Dari .env
					</span>
				{/if}
			</div>
			{#if settingsOpen}
				<ChevronUp class="h-4 w-4 shrink-0" style="color: var(--ink-muted);" />
			{:else}
				<ChevronDown class="h-4 w-4 shrink-0" style="color: var(--ink-muted);" />
			{/if}
		</button>

		{#if settingsOpen}
			<form
				onsubmit={handleSaveConfig}
				class="px-5 pb-5 pt-2 border-t space-y-4"
				style="border-color: var(--border-hairline);"
			>
				<div class="grid grid-cols-1 md:grid-cols-2 gap-4">
					<div class="md:col-span-2">
						<label for="meta-verify-token" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
							Webhook Verify Token (<code class="font-mono">META_WEBHOOK_VERIFY_TOKEN</code>)
						</label>
						<div class="flex flex-col sm:flex-row gap-2">
							<input
								id="meta-verify-token"
								type="text"
								bind:value={cfgVerifyToken}
								placeholder="dfmt_wh_..."
								class="archival-input font-mono text-xs flex-1"
							/>
							<button
								type="button"
								disabled={regeneratingToken}
								onclick={handleRegenerateVerifyToken}
								class="btn-ghost text-xs py-2 px-3 shrink-0"
							>
								<RefreshCw class="h-3.5 w-3.5 {regeneratingToken ? 'animate-spin' : ''}" />
								Generate Acak
							</button>
						</div>
					</div>

					<div>
						<label for="meta-app-id" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
							Meta App ID (<code class="font-mono">META_APP_ID</code>)
						</label>
						<input
							id="meta-app-id"
							type="text"
							bind:value={cfgAppId}
							placeholder="Contoh: 123456789012345"
							class="archival-input font-mono text-xs"
						/>
					</div>

					<div>
						<label for="meta-app-secret" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
							Meta App Secret (<code class="font-mono">META_APP_SECRET</code>)
						</label>
						<input
							id="meta-app-secret"
							type="password"
							bind:value={cfgAppSecret}
							placeholder={statusData?.config.has_app_secret
								? 'Tersimpan terenkripsi (kosongkan jika tidak diubah)'
								: 'Masukkan App Secret dari Meta App Settings → Basic'}
							class="archival-input font-mono text-xs"
						/>
					</div>

					<div>
						<label for="meta-config-id" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
							Unified Login Config ID (<code class="font-mono">META_UNIFIED_LOGIN_CONFIG_ID</code>)
						</label>
						<input
							id="meta-config-id"
							type="text"
							bind:value={cfgConfigId}
							placeholder="Contoh: 987654321098765"
							class="archival-input font-mono text-xs"
						/>
					</div>

					<div>
						<label for="meta-frontend-url" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
							Frontend Base URL (<code class="font-mono">FRONTEND_BASE_URL</code>, Opsional)
						</label>
						<input
							id="meta-frontend-url"
							type="url"
							bind:value={cfgFrontendBaseUrl}
							placeholder={frontendOriginHint || 'https://dashboard.diformat.id'}
							class="archival-input font-mono text-xs"
						/>
					</div>

					<div class="md:col-span-2">
						<label for="meta-redirect-uri" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
							OAuth Redirect URI (<code class="font-mono">META_OAUTH_REDIRECT_URI</code>)
						</label>
						<div class="flex flex-col sm:flex-row gap-2">
							<input
								id="meta-redirect-uri"
								type="url"
								bind:value={cfgRedirectUri}
								placeholder={`${apiBase}/api/v1/integrations/instagram/oauth/callback`}
								class="archival-input font-mono text-xs flex-1"
							/>
							<button
								type="button"
								onclick={fillDefaultRedirectUri}
								class="btn-ghost text-xs py-2 px-3 shrink-0"
							>
								Isi Otomatis
							</button>
						</div>
					</div>
				</div>

				<div class="flex flex-col sm:flex-row sm:items-center justify-between gap-3 pt-2 border-t" style="border-color: var(--border-hairline);">
					<p class="text-[11px] leading-relaxed" style="color: var(--ink-muted);">
						<code class="font-mono">App Secret</code> dienkripsi <strong>AES-256-GCM</strong> di SQLite dan tidak pernah dikirim balik ke browser. Perubahan langsung berlaku tanpa restart server; field yang dikosongkan akan fallback ke <code class="font-mono">.env</code>.
					</p>
					<button type="submit" disabled={savingConfig} class="btn-cobalt text-xs shrink-0">
						<ShieldCheck class="h-4 w-4" />
						{savingConfig ? 'Menyimpan...' : 'Simpan Pengaturan Meta'}
					</button>
				</div>
			</form>
		{/if}
	</section>

	<!-- Recent Webhook Events -->
	<section class="paper-card p-5 space-y-3">
		<h2 class="text-[11px] font-bold uppercase tracking-[0.08em]" style="color: var(--ink-muted);">
			Log Event Webhook Meta Terbaru ({statusData?.recent_webhook_events.length ?? 0})
		</h2>
		{#if !statusData || statusData.recent_webhook_events.length === 0}
			<p class="text-xs" style="color: var(--ink-muted);">
				Belum ada event webhook masuk ke <code class="font-mono">/api/v1/webhooks/meta</code>.
			</p>
		{:else}
			<div class="overflow-x-auto">
				<table class="w-full text-left text-xs">
					<thead>
						<tr class="border-b text-[10px] uppercase tracking-[0.06em]" style="border-color: var(--border-hairline); color: var(--ink-muted);">
							<th class="py-2 pr-3">Waktu</th>
							<th class="py-2 pr-3">Object</th>
							<th class="py-2 pr-3">Field</th>
							<th class="py-2 pr-3">IG Account</th>
							<th class="py-2">Ringkasan</th>
						</tr>
					</thead>
					<tbody class="divide-y" style="border-color: var(--border-hairline);">
						{#each statusData.recent_webhook_events as ev (ev.id)}
							<tr style="color: var(--ink-secondary);">
								<td class="py-2 pr-3 whitespace-nowrap" title={formatShortDate(ev.received_at)}>
									{formatRelativeTime(ev.received_at)}
								</td>
								<td class="py-2 pr-3 font-mono">{ev.object_type}</td>
								<td class="py-2 pr-3 font-mono">{ev.field ?? '—'}</td>
								<td class="py-2 pr-3 font-mono">{ev.ig_account_id ?? '—'}</td>
								<td class="py-2">{ev.summary}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	</section>
</div>

{#if disconnectTarget}
	<div class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-[#0F172A]/60 backdrop-blur-xs">
		<div class="paper-card max-w-md w-full p-6 space-y-4" role="dialog" aria-modal="true">
			<h2 class="text-lg font-extrabold" style="color: var(--ink-primary);">
				Putuskan Koneksi Instagram?
			</h2>
			<p class="text-sm" style="color: var(--ink-secondary);">
				Token terenkripsi untuk <strong>@{disconnectTarget.username ?? disconnectTarget.ig_account_id}</strong> akan dihapus dari database dashboard ini. Kamu bisa menghubungkannya ulang kapan saja via Unified Login.
			</p>
			<div class="flex justify-end gap-2 pt-2">
				<button type="button" onclick={() => (disconnectTarget = null)} class="btn-ghost">
					Batal
				</button>
				<button
					type="button"
					onclick={confirmDisconnect}
					disabled={busyConnId === disconnectTarget.id}
					class="btn-danger"
				>
					<Unlink class="h-4 w-4" />
					Ya, Putuskan
				</button>
			</div>
		</div>
	</div>
{/if}
