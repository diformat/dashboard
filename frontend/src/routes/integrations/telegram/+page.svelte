<script lang="ts">
	import { onMount } from 'svelte';
	import { api } from '#lib/api.ts';
	import { formatRelativeTime } from '#lib/format.ts';
	import type { TelegramDetectedChat, TelegramStatusResponse } from '#lib/types.ts';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import {
		AlertTriangle,
		Bell,
		Bot,
		CheckCircle2,
		RefreshCw,
		Send,
		ShieldCheck,
		Sparkles,
		Trash2,
		XCircle
	} from 'lucide-svelte';

	const gateOptions = [
		{ id: 'order_quote', label: 'Workers · Quote & Panduan', desc: 'Order baru & estimasi harga WA masuk' },
		{ id: 'order_outline', label: 'Workers · Approval Outline', desc: 'Outline BAB siap dicek sebelum build .docx' },
		{ id: 'order_qa', label: 'QA · Audit Dokumen Jadi', desc: 'File .docx jadi & hasil audit QA siap review' },
		{ id: 'carousel_publish', label: 'Designer · Review Carousel IG', desc: 'Slide carousel baru siap di-ACC tayang' },
		{ id: 'research_idea', label: 'Researcher · Ide & Flywheel', desc: 'Ide konten baru atau studi kasus anonim' },
		{ id: 'marketing_weekly_report', label: 'Marketing · Laporan Mingguan', desc: 'Ringkasan performa & Note Singkat LLM' }
	];

	let status = $state<TelegramStatusResponse | null>(null);
	let loading = $state(true);
	let saving = $state(false);
	let detecting = $state(false);
	let testing = $state(false);

	let enabled = $state(true);
	let botTokenInput = $state('');
	let clearBotToken = $state(false);
	let chatIdsInput = $state('');
	let notifyGates = $state<string[]>(gateOptions.map((g) => g.id));
	let notifyWorkplaceNotes = $state(true);
	let notifyInstagramPublish = $state(true);
	let dashboardBaseUrl = $state('');
	let detectedChats = $state<TelegramDetectedChat[]>([]);
	let detectedBotName = $state<string | null>(null);
	let testMessage = $state('');

	function parseChatIds(raw: string): string[] {
		const seen = new Set<string>();
		const out: string[] = [];
		for (const part of raw.split(/[,\n;]/)) {
			const trimmed = part.trim();
			if (trimmed && !seen.has(trimmed)) {
				seen.add(trimmed);
				out.push(trimmed);
			}
		}
		return out;
	}

	function syncFromStatus(data: TelegramStatusResponse) {
		status = data;
		enabled = data.enabled;
		chatIdsInput = data.chat_ids.join(', ');
		notifyGates = [...data.notify_gates];
		notifyWorkplaceNotes = data.notify_workplace_notes;
		notifyInstagramPublish = data.notify_instagram_publish;
		dashboardBaseUrl = data.dashboard_base_url ?? '';
		clearBotToken = false;
	}

	async function loadStatus() {
		loading = true;
		try {
			const data = await api.getTelegramStatus();
			syncFromStatus(data);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memuat status Telegram Bot');
		} finally {
			loading = false;
		}
	}

	function toggleGate(gateId: string) {
		if (notifyGates.includes(gateId)) {
			notifyGates = notifyGates.filter((id) => id !== gateId);
		} else {
			notifyGates = [...notifyGates, gateId];
		}
	}

	function addDetectedChatId(chatId: string) {
		const current = parseChatIds(chatIdsInput);
		if (current.includes(chatId)) {
			toast.success(`Chat ID ${chatId} sudah ada di daftar`);
			return;
		}
		current.push(chatId);
		chatIdsInput = current.join(', ');
		toast.success(`Chat ID ${chatId} ditambahkan! Jangan lupa klik Simpan.`);
	}

	async function refreshTestMeta() {
		try {
			const data = await api.getTelegramStatus();
			if (status) {
				status = {
					...status,
					last_sent_at: data.last_sent_at,
					last_error: data.last_error
				};
			} else {
				syncFromStatus(data);
			}
		} catch {
			// Keep unsaved form state intact on transient status refresh failure
		}
	}

	async function handleDetectChats() {
		detecting = true;
		try {
			const res = await api.detectTelegramChats({
				bot_token: clearBotToken ? undefined : botTokenInput.trim() || undefined
			});
			detectedChats = res.chats;
			detectedBotName = res.bot_username ? `@${res.bot_username}` : res.bot_first_name;
			if (res.chats.length === 0) {
				toast.error('Belum ada chat masuk ke bot. Kirim /start dulu ke bot kamu di Telegram lalu coba lagi.');
			} else {
				toast.success(`${res.chats.length} chat Telegram terdeteksi!`);
				if (!chatIdsInput.trim() && res.chats.length === 1) {
					chatIdsInput = res.chats[0].chat_id;
				}
			}
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal mendeteksi Chat ID Telegram');
		} finally {
			detecting = false;
		}
	}

	async function handleSave(e: SubmitEvent) {
		e.preventDefault();
		saving = true;
		try {
			const updated = await api.updateTelegramConfig({
				enabled,
				bot_token: clearBotToken ? undefined : botTokenInput.trim() || undefined,
				clear_bot_token: clearBotToken,
				chat_ids: parseChatIds(chatIdsInput),
				notify_gates: notifyGates,
				notify_workplace_notes: notifyWorkplaceNotes,
				notify_instagram_publish: notifyInstagramPublish,
				dashboard_base_url: dashboardBaseUrl.trim() || ''
			});
			botTokenInput = '';
			detectedChats = [];
			detectedBotName = null;
			syncFromStatus(updated);
			toast.success('Pengaturan notifikasi Telegram Bot tersimpan!');
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal menyimpan pengaturan Telegram');
		} finally {
			saving = false;
		}
	}

	async function handleSendTest() {
		testing = true;
		try {
			const res = await api.sendTelegramTest({
				message: testMessage.trim() || undefined
			});
			toast.success(res.message);
			await refreshTestMeta();
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal mengirim pesan test Telegram');
			await refreshTestMeta();
		} finally {
			testing = false;
		}
	}

	onMount(() => {
		loadStatus();
	});
</script>

<svelte:head>
	<title>Telegram Bot — Notifikasi Real-time — diformat.id</title>
</svelte:head>

<div class="space-y-6">
	<!-- Header -->
	<div class="flex flex-col md:flex-row md:items-end justify-between gap-4">
		<div class="space-y-2">
			<span class="pill-label pill-cobalt">
				<Send class="h-3.5 w-3.5" />
				Integrasi &amp; API · Push Real-time
			</span>
			<h1 class="text-3xl sm:text-4xl font-extrabold tracking-[-0.03em] leading-[1.1]" style="color: var(--ink-primary);">
				Notifikasi <span class="stabilo-mark">Telegram Bot.</span>
			</h1>
			<p class="text-sm max-w-2xl" style="color: var(--ink-muted);">
				Kirim alert real-time ke Telegram pribadi kamu (atau grup tim) setiap kali ada order baru, hasil QA, carousel siap review, ide riset, laporan marketing, atau catatan baru di Note Board.
			</p>
		</div>

		<button type="button" onclick={() => loadStatus()} disabled={loading} class="btn-ghost shrink-0">
			<RefreshCw class="h-4 w-4 {loading ? 'animate-spin' : ''}" />
			Refresh
		</button>
	</div>

	{#if loading && !status}
		<div class="paper-card p-10 text-center text-sm" style="color: var(--ink-muted);">
			Memuat konfigurasi Telegram Bot...
		</div>
	{:else if !loading && !status}
		<div class="paper-card p-10 text-center space-y-3">
			<AlertTriangle class="h-7 w-7 mx-auto" style="color: var(--danger);" />
			<p class="text-sm font-bold" style="color: var(--ink-primary);">
				Gagal memuat status integrasi Telegram Bot.
			</p>
			<p class="text-xs" style="color: var(--ink-muted);">
				Periksa koneksi ke server API lalu coba muat ulang.
			</p>
			<button type="button" onclick={() => loadStatus()} class="btn-cobalt text-xs py-2 px-4">
				<RefreshCw class="h-3.5 w-3.5" />
				Coba Lagi
			</button>
		</div>
	{:else if status}
		<!-- Status Banner -->
		<div
			class="rounded-2xl border p-4 sm:p-5 flex flex-col sm:flex-row sm:items-center justify-between gap-3"
			style={status.configured && status.enabled
				? 'background-color: var(--success-soft); border-color: var(--success-border); color: var(--success);'
				: status.configured && !status.enabled
					? 'background-color: rgba(245, 158, 11, 0.12); border-color: rgba(245, 158, 11, 0.35); color: #B45309;'
					: 'background-color: var(--accent-soft); border-color: var(--accent-soft-border); color: var(--accent-text);'}
		>
			<div class="flex items-start gap-3">
				{#if status.configured && status.enabled}
					<CheckCircle2 class="h-5 w-5 shrink-0 mt-0.5" />
				{:else if status.configured && !status.enabled}
					<XCircle class="h-5 w-5 shrink-0 mt-0.5" />
				{:else}
					<Bot class="h-5 w-5 shrink-0 mt-0.5" />
				{/if}
				<div class="space-y-0.5">
					<p class="font-extrabold text-sm sm:text-base">
						{#if status.configured && status.enabled}
							Aktif · {status.bot_username ? `@${status.bot_username}` : 'Bot Terhubung'} → {status.chat_ids.length} Chat ID
						{:else if status.configured && !status.enabled}
							Terkonfigurasi tapi sedang dijeda (Nonaktif)
						{:else}
							Belum Dikonfigurasi — Ikuti 3 langkah di bawah untuk mengaktifkan notif real-time
						{/if}
					</p>
					<p class="text-xs opacity-90">
						{#if status.last_sent_at}
							Pengiriman terakhir: <strong>{formatRelativeTime(status.last_sent_at)}</strong>
						{:else}
							Belum ada pesan terkirim dari server ini.
						{/if}
						{#if status.has_db_overrides}
							· Token tersimpan terenkripsi (AES-256-GCM)
						{/if}
					</p>
				</div>
			</div>

			{#if status.configured}
				<button
					type="button"
					disabled={testing}
					onclick={handleSendTest}
					class="btn-cobalt text-xs py-2 px-3.5 shrink-0"
				>
					<Send class="h-3.5 w-3.5" />
					{testing ? 'Mengirim...' : 'Kirim Pesan Test'}
				</button>
			{/if}
		</div>

		{#if status.last_error}
			<div
				class="rounded-xl border px-4 py-3 flex items-start gap-2.5 text-xs"
				style="background-color: var(--danger-soft); border-color: var(--danger-border); color: var(--danger);"
			>
				<AlertTriangle class="h-4 w-4 shrink-0 mt-0.5" />
				<div>
					<p class="font-bold">Error pengiriman Telegram terakhir:</p>
					<p class="font-mono mt-0.5 break-words">{status.last_error}</p>
				</div>
			</div>
		{/if}

		<!-- 3-Step Setup Guide -->
		<div class="grid grid-cols-1 md:grid-cols-3 gap-3.5">
			<div class="paper-card p-4 space-y-1.5">
				<span class="pill-label pill-cobalt text-[10px]">Langkah 1</span>
				<h2 class="font-extrabold text-sm" style="color: var(--ink-primary);">Buat Bot di @BotFather</h2>
				<p class="text-xs leading-relaxed" style="color: var(--ink-muted);">
					Buka Telegram → cari <strong>@BotFather</strong> → kirim <code>/newbot</code> → ikuti nama bot → salin <strong>Bot Token</strong> yang diberikan.
				</p>
			</div>

			<div class="paper-card p-4 space-y-1.5">
				<span class="pill-label pill-cobalt text-[10px]">Langkah 2</span>
				<h2 class="font-extrabold text-sm" style="color: var(--ink-primary);">Chat /start ke Bot Kamu</h2>
				<p class="text-xs leading-relaxed" style="color: var(--ink-muted);">
					Dari akun Telegram yang terhubung ke nomor HP kamu, buka bot yang baru dibuat lalu tekan <strong>Start</strong> (atau tambahkan ke grup tim). Telegram wajib ini agar bot diizinkan kirim pesan ke kamu.
				</p>
			</div>

			<div class="paper-card p-4 space-y-1.5">
				<span class="pill-label pill-cobalt text-[10px]">Langkah 3</span>
				<h2 class="font-extrabold text-sm" style="color: var(--ink-primary);">Deteksi ID &amp; Kirim Test</h2>
				<p class="text-xs leading-relaxed" style="color: var(--ink-muted);">
					Tempel Bot Token di form bawah → klik <strong>Deteksi Chat ID Otomatis</strong> → klik namamu → <strong>Simpan Pengaturan</strong> → klik <strong>Kirim Pesan Test</strong>.
				</p>
			</div>
		</div>

		<!-- Main Configuration Form -->
		<form onsubmit={handleSave} class="paper-card p-5 sm:p-6 space-y-5">
			<div class="flex flex-wrap items-center justify-between gap-3 pb-3 border-b" style="border-color: var(--border-hairline);">
				<div class="space-y-0.5">
					<h2 class="text-base sm:text-lg font-extrabold inline-flex items-center gap-2" style="color: var(--ink-primary);">
						<Bell class="h-4.5 w-4.5 text-[#2563EB]" />
						Konfigurasi Telegram Bot
					</h2>
					<p class="text-xs" style="color: var(--ink-muted);">
						Bot API Telegram menggunakan Chat ID numerik akun nomor kamu (bukan nomor HP mentah).
					</p>
				</div>

				<label class="inline-flex items-center gap-2 cursor-pointer select-none rounded-xl border px-3 py-1.5 text-xs font-bold" style="border-color: var(--border-hairline); background-color: var(--bg-elevated); color: var(--ink-primary);">
					<input type="checkbox" class="accent-[#2563EB] h-4 w-4" bind:checked={enabled} />
					<span>Notifikasi Aktif</span>
				</label>
			</div>

			<!-- Bot Token -->
			<div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
				<div class="space-y-1.5">
					<div class="flex items-center justify-between gap-2">
						<label for="tg-bot-token" class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-secondary);">
							Bot Token (@BotFather)
						</label>
						{#if status.has_bot_token && !clearBotToken}
							<span class="text-[10.5px] font-mono font-bold" style="color: var(--success);">
								Tersimpan: {status.bot_token_masked}
							</span>
						{/if}
					</div>
					<input
						id="tg-bot-token"
						type="password"
						autocomplete="off"
						class="archival-input font-mono text-xs"
						placeholder={status.has_bot_token ? 'Kosongkan jika tidak ingin mengganti token' : '1234567890:AAHxxxxxxxxxxxxxxxxxxxxxxxxxxx'}
						bind:value={botTokenInput}
						oninput={() => {
							detectedChats = [];
							detectedBotName = null;
						}}
						disabled={clearBotToken}
					/>
					{#if status.has_bot_token}
						<label class="inline-flex items-center gap-1.5 text-[11px] font-semibold cursor-pointer" style="color: var(--danger);">
							<input
								type="checkbox"
								class="accent-[#DC2626]"
								bind:checked={clearBotToken}
								onchange={() => {
									detectedChats = [];
									detectedBotName = null;
								}}
							/>
							<Trash2 class="h-3 w-3" />
							Hapus token yang tersimpan
						</label>
					{/if}
				</div>

				<!-- Target Chat IDs -->
				<div class="space-y-1.5">
					<div class="flex items-center justify-between gap-2">
						<label for="tg-chat-ids" class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-secondary);">
							Target Chat ID (Pribadi / Grup)
						</label>
						<button
							type="button"
							disabled={detecting || clearBotToken || (!botTokenInput.trim() && !status.has_bot_token)}
							onclick={handleDetectChats}
							class="text-[11px] font-extrabold hover:underline inline-flex items-center gap-1 cursor-pointer disabled:opacity-50"
							style="color: var(--accent-text);"
						>
							<Sparkles class="h-3 w-3" />
							{detecting ? 'Mendeteksi...' : 'Deteksi Chat ID Otomatis'}
						</button>
					</div>
					<input
						id="tg-chat-ids"
						type="text"
						class="archival-input font-mono text-xs"
						placeholder="Contoh: 123456789 atau 123456789, -100987654321"
						bind:value={chatIdsInput}
					/>
					<p class="text-[11px]" style="color: var(--ink-muted);">
						Pisahkan dengan koma jika ingin kirim ke akun pribadi sekaligus grup tim.
					</p>
				</div>
			</div>

			<!-- Auto-detected chats pills -->
			{#if detectedChats.length > 0}
				<div class="rounded-xl border p-3.5 space-y-2" style="border-color: var(--accent-soft-border); background-color: var(--accent-soft);">
					<p class="text-[11px] font-extrabold uppercase tracking-[0.06em]" style="color: var(--accent-text);">
						Chat Terdeteksi {detectedBotName ? `di ${detectedBotName}` : ''} — Klik untuk menambahkan:
					</p>
					<div class="flex flex-wrap gap-2">
						{#each detectedChats as chat (chat.chat_id)}
							<button
								type="button"
								onclick={() => addDetectedChatId(chat.chat_id)}
								class="rounded-xl border px-3 py-2 text-left text-xs transition-colors hover:border-[#2563EB] cursor-pointer"
								style="background-color: var(--bg-canvas); border-color: var(--border-hairline); color: var(--ink-primary);"
							>
								<p class="font-extrabold">
									{chat.title}
									{#if chat.username}
										<span class="font-normal opacity-70">@{chat.username}</span>
									{/if}
								</p>
								<p class="font-mono text-[10.5px]" style="color: var(--accent-text);">
									{chat.chat_id} · {chat.chat_type}
								</p>
							</button>
						{/each}
					</div>
				</div>
			{/if}

			<!-- Dashboard Base URL for Deep Link Buttons -->
			<div class="space-y-1.5">
				<label for="tg-base-url" class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-secondary);">
					URL Dashboard untuk Tombol “Buka di Dashboard”
				</label>
				<input
					id="tg-base-url"
					type="url"
					class="archival-input text-xs max-w-lg"
					placeholder="https://dashboard.diformat.id"
					bind:value={dashboardBaseUrl}
				/>
				<p class="text-[11px]" style="color: var(--ink-muted);">
					Gunakan <code>https://</code> agar Telegram menampilkan tombol inline interaktif di bawah pesan.
				</p>
			</div>

			<!-- Notification Triggers -->
			<div class="space-y-3 pt-2 border-t" style="border-color: var(--border-hairline);">
				<p class="text-[11px] font-bold uppercase tracking-[0.06em]" style="color: var(--ink-secondary);">
					Pilih Event &amp; Divisi yang Dikirim ke Telegram
				</p>

				<div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2.5">
					{#each gateOptions as gate (gate.id)}
						<label
							class="rounded-xl border p-3 flex items-start gap-2.5 cursor-pointer transition-colors hover:border-[#2563EB]"
							style="border-color: {notifyGates.includes(gate.id) ? 'var(--accent-soft-border)' : 'var(--border-hairline)'}; background-color: {notifyGates.includes(gate.id) ? 'var(--accent-soft)' : 'var(--bg-elevated)'};"
						>
							<input
								type="checkbox"
								class="accent-[#2563EB] h-4 w-4 mt-0.5 shrink-0"
								checked={notifyGates.includes(gate.id)}
								onchange={() => toggleGate(gate.id)}
							/>
							<div class="min-w-0">
								<p class="text-xs font-extrabold" style="color: var(--ink-primary);">{gate.label}</p>
								<p class="text-[11px] leading-snug mt-0.5" style="color: var(--ink-muted);">{gate.desc}</p>
							</div>
						</label>
					{/each}

					<label
						class="rounded-xl border p-3 flex items-start gap-2.5 cursor-pointer transition-colors hover:border-[#2563EB]"
						style="border-color: {notifyWorkplaceNotes ? 'var(--accent-soft-border)' : 'var(--border-hairline)'}; background-color: {notifyWorkplaceNotes ? 'var(--accent-soft)' : 'var(--bg-elevated)'};"
					>
						<input
							type="checkbox"
							class="accent-[#2563EB] h-4 w-4 mt-0.5 shrink-0"
							bind:checked={notifyWorkplaceNotes}
						/>
						<div class="min-w-0">
							<p class="text-xs font-extrabold" style="color: var(--ink-primary);">Workplace · Note Board</p>
							<p class="text-[11px] leading-snug mt-0.5" style="color: var(--ink-muted);">Alert saat divisi lain menempel catatan baru</p>
						</div>
					</label>

					<label
						class="rounded-xl border p-3 flex items-start gap-2.5 cursor-pointer transition-colors hover:border-[#2563EB]"
						style="border-color: {notifyInstagramPublish ? 'var(--accent-soft-border)' : 'var(--border-hairline)'}; background-color: {notifyInstagramPublish ? 'var(--accent-soft)' : 'var(--bg-elevated)'};"
					>
						<input
							type="checkbox"
							class="accent-[#2563EB] h-4 w-4 mt-0.5 shrink-0"
							bind:checked={notifyInstagramPublish}
						/>
						<div class="min-w-0">
							<p class="text-xs font-extrabold" style="color: var(--ink-primary);">Instagram · Publish Status</p>
							<p class="text-[11px] leading-snug mt-0.5" style="color: var(--ink-muted);">Alert saat carousel berhasil tayang atau gagal</p>
						</div>
					</label>
				</div>
			</div>

			<!-- Actions -->
			<div class="flex flex-col sm:flex-row sm:items-center justify-between gap-3 pt-3 border-t" style="border-color: var(--border-hairline);">
				<div class="flex items-center gap-2 text-xs" style="color: var(--ink-muted);">
					<ShieldCheck class="h-4 w-4 text-emerald-600 shrink-0" />
					<span>Token dienkripsi sebelum disimpan di SQLite dan tidak pernah ditampilkan ulang.</span>
				</div>

				<div class="flex flex-wrap items-center gap-2 shrink-0">
					<button type="submit" disabled={saving} class="btn-cobalt text-xs py-2.5 px-4">
						{saving ? 'Menyimpan...' : 'Simpan Pengaturan'}
					</button>
				</div>
			</div>
		</form>

		<!-- Quick Test Message Box -->
		{#if status.configured}
			<div class="paper-card p-5 flex flex-col sm:flex-row sm:items-center gap-3">
				<input
					type="text"
					class="archival-input text-xs flex-1"
					placeholder="Pesan test kustom (opsional)..."
					bind:value={testMessage}
				/>
				<button
					type="button"
					disabled={testing}
					onclick={handleSendTest}
					class="btn-ghost text-xs py-2 px-4 shrink-0"
				>
					<Send class="h-3.5 w-3.5" />
					{testing ? 'Mengirim Test...' : 'Tes Kirim Sekarang'}
				</button>
			</div>
		{/if}
	{/if}
</div>
