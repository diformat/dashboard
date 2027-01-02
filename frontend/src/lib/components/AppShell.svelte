<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import { api, getDisplayApiBaseUrl } from '#lib/api.ts';
	import {
		DIVISION_META,
		extractOrderNotificationMeta,
		formatRelativeTime,
		formatReporterName,
		formatShortDate,
		GATE_TYPE_META,
		getDivisionForGate,
		permissionEntityHref
	} from '#lib/format.ts';
	import { auth } from '#lib/stores/auth.svelte.ts';
	import { inbox } from '#lib/stores/inbox.svelte.ts';
	import { theme } from '#lib/stores/theme.svelte.ts';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import DiformatLogo from './DiformatLogo.svelte';
	import DivisionIcon from './DivisionIcon.svelte';
	import {
		Bell,
		BookOpen,
		Briefcase,
		Building2,
		CalendarClock,
		Camera,
		CheckCircle2,
		ChevronRight,
		Compass,
		ExternalLink,
		FileCheck,
		FileText,
		Globe,
		KeyRound,
		LogOut,
		Megaphone,
		Menu,
		Moon,
		Palette,
		PanelLeftClose,
		PanelLeftOpen,
		Radar,
		RefreshCw,
		Send,
		ShieldCheck,
		Sun,
		User,
		X
	} from 'lucide-svelte';
	import type { Snippet } from 'svelte';

	interface Props {
		children: Snippet;
	}

	let { children }: Props = $props();

	const SIDEBAR_STORAGE_KEY = 'diformat_sidebar_collapsed';

	let collapsed = $state(false);
	let mobileDrawerOpen = $state(false);
	let notifOpen = $state(false);
	let busyNotifId = $state<string | null>(null);

	let showPasswordModal = $state(false);
	let currentPassword = $state('');
	let newPassword = $state('');
	let savingPassword = $state(false);

	const apiDocsUrl = $derived(`${getDisplayApiBaseUrl()}/docs`);
	const pathname = $derived(page.url.pathname);

	const isKantorActive = $derived(pathname.startsWith('/kantor'));
	const isWorkersActive = $derived(pathname.startsWith('/orders'));
	const isQaActive = $derived(pathname.startsWith('/qa'));
	const isScoutActive = $derived(pathname.startsWith('/scout'));
	const isDesignerActive = $derived(pathname === '/' || pathname.startsWith('/carousels'));
	const isResearcherActive = $derived(pathname.startsWith('/research'));
	const isMarketingActive = $derived(pathname.startsWith('/marketing'));
	const isInstagramActive = $derived(pathname.startsWith('/integrations/instagram'));
	const isTelegramActive = $derived(pathname.startsWith('/integrations/telegram'));
	const isKeysActive = $derived(pathname.startsWith('/keys'));
	const isInboxActive = $derived(pathname.startsWith('/inbox'));

	const popoverEntries = $derived(
		inbox.pendingItems.slice(0, 6).map((item) => ({
			item,
			division: getDivisionForGate(item.gate_type),
			orderMeta: extractOrderNotificationMeta(item)
		}))
	);

	const breadcrumb = $derived.by(() => {
		if (isKantorActive) {
			return { group: 'Workplace', current: 'Kantor · Monitoring Divisi' };
		}
		if (isWorkersActive) {
			return {
				group: 'Divisi',
				current: pathname.startsWith('/orders/') ? 'Workers · Detail Order' : 'Workers'
			};
		}
		if (isQaActive) {
			return { group: 'Divisi', current: 'QA · Dokumen Jadi' };
		}
		if (isScoutActive) {
			return { group: 'Divisi', current: 'Scout · Company Intel' };
		}
		if (isResearcherActive) {
			return { group: 'Divisi', current: 'Researcher' };
		}
		if (isMarketingActive) {
			return { group: 'Divisi', current: 'Marketing' };
		}
		if (isInstagramActive) {
			return { group: 'Integrasi & API', current: 'Instagram Unified Login' };
		}
		if (isTelegramActive) {
			return { group: 'Integrasi & API', current: 'Telegram Bot' };
		}
		if (isKeysActive) {
			return { group: 'Integrasi & API', current: 'API Keys & Token' };
		}
		if (isInboxActive) {
			return { group: 'Executive', current: 'Notifikasi & Persetujuan' };
		}
		return {
			group: 'Divisi',
			current: pathname.startsWith('/carousels/') ? 'Designer · Studio Slide' : 'Designer'
		};
	});

	onMount(() => {
		try {
			collapsed = localStorage.getItem(SIDEBAR_STORAGE_KEY) === '1';
		} catch {
			collapsed = false;
		}
		if (auth.user) {
			inbox.refresh();
		}
	});

	function toggleSidebarCollapse() {
		collapsed = !collapsed;
		try {
			localStorage.setItem(SIDEBAR_STORAGE_KEY, collapsed ? '1' : '0');
		} catch {
			// ignore storage failure
		}
	}

	function closeOverlays() {
		notifOpen = false;
		mobileDrawerOpen = false;
	}

	function closePasswordModal() {
		showPasswordModal = false;
		currentPassword = '';
		newPassword = '';
	}

	function handleWindowKeydown(e: KeyboardEvent) {
		if (e.key === 'Escape') {
			notifOpen = false;
			mobileDrawerOpen = false;
			if (showPasswordModal) closePasswordModal();
		}
	}

	async function handleQuickApprove(id: string, title: string) {
		busyNotifId = id;
		try {
			await inbox.decideAndRefresh(id, 'approve');
			toast.success(`"${title}" sudah di-ACC!`);
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal memberi ACC');
		} finally {
			busyNotifId = null;
		}
	}

	function handleLogout() {
		inbox.reset();
		auth.logout();
		goto('/login');
	}

	async function handlePasswordChange(e: SubmitEvent) {
		e.preventDefault();
		savingPassword = true;
		try {
			await api.changePassword(currentPassword, newPassword);
			toast.success('Password admin berhasil diperbarui');
			closePasswordModal();
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal mengganti password');
		} finally {
			savingPassword = false;
		}
	}
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="min-h-screen flex" style="background-color: var(--bg-canvas);">
	<!-- Desktop Cloudflare-style Ultra-Compact Left Sidebar -->
	<aside
		class="hidden lg:flex flex-col shrink-0 sticky top-0 h-screen border-r transition-[width] duration-200 z-20 {collapsed
			? 'w-[46px]'
			: 'w-[176px]'}"
		style="background-color: var(--bg-sidebar); border-color: var(--border-hairline);"
		aria-label="Sidebar navigasi"
	>
		<!-- Brand Header -->
		<div
			class="h-12 shrink-0 border-b flex items-center {collapsed
				? 'justify-center px-1'
				: 'justify-between px-2.5'}"
			style="border-color: var(--border-hairline);"
		>
			<a href="/" class="shrink-0 focus:outline-none inline-flex items-center gap-1 min-w-0">
				<DiformatLogo variant={collapsed ? 'mark' : 'full'} size="xs" />
			</a>
			{#if !collapsed}
				<span
					class="rounded px-1 py-0.5 text-[8.5px] font-bold uppercase tracking-[0.06em] shrink-0 leading-none"
					style="background-color: var(--accent-soft); color: var(--accent-text);"
				>
					Exec
				</span>
			{/if}
		</div>

		<!-- Grouped Navigation -->
		<nav class="sidebar-scroll flex-1 overflow-y-auto px-1.5 py-2.5 space-y-3" aria-label="Menu utama">
			<!-- Group 0: WORKPLACE -->
			<div class="space-y-0.5">
				{#if !collapsed}
					<p
						class="px-2 pb-0.5 text-[8.5px] font-extrabold uppercase tracking-[0.1em] opacity-65"
						style="color: var(--ink-muted);"
					>
						Workplace
					</p>
				{/if}

				<a
					href="/kantor"
					class="sidebar-link {isKantorActive ? 'sidebar-link-active' : ''} {collapsed
						? 'justify-center px-0'
						: ''}"
					title="Kantor — Monitoring Semua Divisi"
				>
					<Building2 class="h-3.5 w-3.5 shrink-0" />
					{#if !collapsed}
						<span class="truncate">Kantor</span>
					{/if}
				</a>
			</div>

			<!-- Group 1: DIVISI -->
			<div class="space-y-0.5">
				{#if !collapsed}
					<p
						class="px-2 pb-0.5 text-[8.5px] font-extrabold uppercase tracking-[0.1em] opacity-65"
						style="color: var(--ink-muted);"
					>
						Divisi
					</p>
				{:else}
					<div class="mx-1.5 mb-1 border-t" style="border-color: var(--border-hairline);"></div>
				{/if}

				<a
					href="/orders"
					class="sidebar-link {isWorkersActive ? 'sidebar-link-active' : ''} {collapsed
						? 'justify-center px-0'
						: ''}"
					title="Workers — Data Mentah & Produksi Laporan"
				>
					<Briefcase class="h-3.5 w-3.5 shrink-0" />
					{#if !collapsed}
						<span class="truncate">Workers</span>
					{/if}
				</a>

				<a
					href="/qa"
					class="sidebar-link {isQaActive ? 'sidebar-link-active' : ''} {collapsed
						? 'justify-center px-0'
						: ''}"
					title="QA — Audit Dokumen Jadi (.docx)"
				>
					<FileCheck class="h-3.5 w-3.5 shrink-0" />
					{#if !collapsed}
						<span class="truncate">QA</span>
					{/if}
				</a>

				<a
					href="/scout"
					class="sidebar-link {isScoutActive ? 'sidebar-link-active' : ''} {collapsed
						? 'justify-center px-0'
						: ''}"
					title="Scout — Company Intel & Scraper"
				>
					<Radar class="h-3.5 w-3.5 shrink-0" />
					{#if !collapsed}
						<span class="truncate">Scout</span>
					{/if}
				</a>

				<a
					href="/"
					class="sidebar-link {isDesignerActive ? 'sidebar-link-active' : ''} {collapsed
						? 'justify-center px-0'
						: ''}"
					title="Designer — Carousel Instagram"
				>
					<Palette class="h-3.5 w-3.5 shrink-0" />
					{#if !collapsed}
						<span class="truncate">Designer</span>
					{/if}
				</a>

				<a
					href="/research"
					class="sidebar-link {isResearcherActive ? 'sidebar-link-active' : ''} {collapsed
						? 'justify-center px-0'
						: ''}"
					title="Researcher — Riset & Studi Kasus"
				>
					<Compass class="h-3.5 w-3.5 shrink-0" />
					{#if !collapsed}
						<span class="truncate">Researcher</span>
					{/if}
				</a>

				<a
					href="/marketing"
					class="sidebar-link {isMarketingActive ? 'sidebar-link-active' : ''} {collapsed
						? 'justify-center px-0'
						: ''}"
					title="Marketing — Analitik & Laporan Mingguan"
				>
					<Megaphone class="h-3.5 w-3.5 shrink-0" />
					{#if !collapsed}
						<span class="truncate">Marketing</span>
					{/if}
				</a>
			</div>

			<!-- Group 2: LAYANAN KLIEN -->
			<div class="space-y-0.5">
				{#if !collapsed}
					<p
						class="px-2 pb-0.5 text-[8.5px] font-extrabold uppercase tracking-[0.1em] opacity-65"
						style="color: var(--ink-muted);"
					>
						Layanan Klien
					</p>
				{:else}
					<div class="mx-1.5 mb-1 border-t" style="border-color: var(--border-hairline);"></div>
				{/if}

				<a
					href="/order"
					target="_blank"
					rel="noopener noreferrer"
					class="sidebar-link {collapsed ? 'justify-center px-0' : ''}"
					title="Form Order Klien — Halaman intake publik"
				>
					<Globe class="h-3.5 w-3.5 shrink-0" />
					{#if !collapsed}
						<span class="flex-1 truncate">Form Order</span>
						<ExternalLink class="h-2.5 w-2.5 shrink-0 opacity-55" />
					{/if}
				</a>
			</div>

			<!-- Group 3: INTEGRASI & API -->
			<div class="space-y-0.5">
				{#if !collapsed}
					<p
						class="px-2 pb-0.5 text-[8.5px] font-extrabold uppercase tracking-[0.1em] opacity-65"
						style="color: var(--ink-muted);"
					>
						Integrasi &amp; API
					</p>
				{:else}
					<div class="mx-1.5 mb-1 border-t" style="border-color: var(--border-hairline);"></div>
				{/if}

				<a
					href="/integrations/instagram"
					class="sidebar-link {isInstagramActive ? 'sidebar-link-active' : ''} {collapsed
						? 'justify-center px-0'
						: ''}"
					title="Instagram — Unified Login & Direct Publish"
				>
					<Camera class="h-3.5 w-3.5 shrink-0" />
					{#if !collapsed}
						<span class="truncate">Instagram</span>
					{/if}
				</a>

				<a
					href="/integrations/telegram"
					class="sidebar-link {isTelegramActive ? 'sidebar-link-active' : ''} {collapsed
						? 'justify-center px-0'
						: ''}"
					title="Telegram Bot — Notifikasi Real-time"
				>
					<Send class="h-3.5 w-3.5 shrink-0" />
					{#if !collapsed}
						<span class="truncate">Telegram Bot</span>
					{/if}
				</a>

				<a
					href="/keys"
					class="sidebar-link {isKeysActive ? 'sidebar-link-active' : ''} {collapsed
						? 'justify-center px-0'
						: ''}"
					title="API Keys — Token otomasi & scope"
				>
					<KeyRound class="h-3.5 w-3.5 shrink-0" />
					{#if !collapsed}
						<span class="truncate">API Keys</span>
					{/if}
				</a>

				<a
					href={apiDocsUrl}
					target="_blank"
					rel="noopener noreferrer"
					class="sidebar-link {collapsed ? 'justify-center px-0' : ''}"
					title="Docs API — OpenAPI / Scalar"
				>
					<BookOpen class="h-3.5 w-3.5 shrink-0" />
					{#if !collapsed}
						<span class="flex-1 truncate">Docs API</span>
						<ExternalLink class="h-2.5 w-2.5 shrink-0 opacity-55" />
					{/if}
				</a>
			</div>

			<!-- Group 4: PENGATURAN -->
			<div class="space-y-0.5">
				{#if !collapsed}
					<p
						class="px-2 pb-0.5 text-[8.5px] font-extrabold uppercase tracking-[0.1em] opacity-65"
						style="color: var(--ink-muted);"
					>
						Pengaturan
					</p>
				{:else}
					<div class="mx-1.5 mb-1 border-t" style="border-color: var(--border-hairline);"></div>
				{/if}

				<button
					type="button"
					onclick={() => (showPasswordModal = true)}
					class="sidebar-link w-full text-left {collapsed ? 'justify-center px-0' : ''}"
					title="Keamanan Akun — Ubah password admin"
				>
					<ShieldCheck class="h-3.5 w-3.5 shrink-0" />
					{#if !collapsed}
						<span class="truncate">Keamanan Akun</span>
					{/if}
				</button>
			</div>
		</nav>

		<!-- Sidebar Collapse Footer -->
		<div class="shrink-0 border-t p-1.5" style="border-color: var(--border-hairline);">
			<button
				type="button"
				onclick={toggleSidebarCollapse}
				class="sidebar-link w-full {collapsed ? 'justify-center px-0' : ''}"
				aria-label={collapsed ? 'Perluas sidebar' : 'Kecilkan sidebar'}
				title={collapsed ? 'Perluas sidebar' : 'Kecilkan sidebar'}
			>
				{#if collapsed}
					<PanelLeftOpen class="h-3.5 w-3.5 shrink-0" />
				{:else}
					<PanelLeftClose class="h-3.5 w-3.5 shrink-0" />
					<span class="text-[11px] font-semibold truncate">Kecilkan</span>
				{/if}
			</button>
		</div>
	</aside>

	<!-- Mobile Slide-Over Drawer -->
	{#if mobileDrawerOpen}
		<div class="lg:hidden fixed inset-0 z-50 flex">
			<button
				type="button"
				class="fixed inset-0 bg-[#0F172A]/60 backdrop-blur-xs cursor-default"
				aria-label="Tutup menu navigasi"
				onclick={() => (mobileDrawerOpen = false)}
			></button>

			<aside
				class="relative z-10 flex flex-col w-52 max-w-[74vw] h-full border-r shadow-2xl"
				style="background-color: var(--bg-sidebar); border-color: var(--border-hairline);"
				aria-label="Menu navigasi mobile"
			>
				<div
					class="h-12 shrink-0 border-b px-2.5 flex items-center justify-between"
					style="border-color: var(--border-hairline);"
				>
					<div class="flex items-center gap-1.5 min-w-0">
						<DiformatLogo variant="full" size="xs" />
						<span
							class="rounded px-1 py-0.5 text-[8.5px] font-bold uppercase tracking-[0.06em] shrink-0 leading-none"
							style="background-color: var(--accent-soft); color: var(--accent-text);"
						>
							Exec
						</span>
					</div>
					<button
						type="button"
						onclick={() => (mobileDrawerOpen = false)}
						class="btn-ghost p-1"
						aria-label="Tutup menu"
					>
						<X class="h-3.5 w-3.5" />
					</button>
				</div>

				<nav class="sidebar-scroll flex-1 overflow-y-auto px-1.5 py-2.5 space-y-3">
					<div class="space-y-0.5">
						<p class="px-2 pb-0.5 text-[8.5px] font-extrabold uppercase tracking-[0.1em] opacity-65" style="color: var(--ink-muted);">
							Workplace
						</p>
						<a href="/kantor" onclick={closeOverlays} class="sidebar-link {isKantorActive ? 'sidebar-link-active' : ''}">
							<Building2 class="h-3.5 w-3.5 shrink-0" />
							<span class="truncate">Kantor</span>
						</a>
					</div>

					<div class="space-y-0.5">
						<p class="px-2 pb-0.5 text-[8.5px] font-extrabold uppercase tracking-[0.1em] opacity-65" style="color: var(--ink-muted);">
							Divisi
						</p>
						<a href="/orders" onclick={closeOverlays} class="sidebar-link {isWorkersActive ? 'sidebar-link-active' : ''}">
							<Briefcase class="h-3.5 w-3.5 shrink-0" />
							<span class="truncate">Workers</span>
						</a>
						<a href="/qa" onclick={closeOverlays} class="sidebar-link {isQaActive ? 'sidebar-link-active' : ''}">
							<FileCheck class="h-3.5 w-3.5 shrink-0" />
							<span class="truncate">QA</span>
						</a>
						<a href="/scout" onclick={closeOverlays} class="sidebar-link {isScoutActive ? 'sidebar-link-active' : ''}">
							<Radar class="h-3.5 w-3.5 shrink-0" />
							<span class="truncate">Scout</span>
						</a>
						<a href="/" onclick={closeOverlays} class="sidebar-link {isDesignerActive ? 'sidebar-link-active' : ''}">
							<Palette class="h-3.5 w-3.5 shrink-0" />
							<span class="truncate">Designer</span>
						</a>
						<a href="/research" onclick={closeOverlays} class="sidebar-link {isResearcherActive ? 'sidebar-link-active' : ''}">
							<Compass class="h-3.5 w-3.5 shrink-0" />
							<span class="truncate">Researcher</span>
						</a>
						<a href="/marketing" onclick={closeOverlays} class="sidebar-link {isMarketingActive ? 'sidebar-link-active' : ''}">
							<Megaphone class="h-3.5 w-3.5 shrink-0" />
							<span class="truncate">Marketing</span>
						</a>
					</div>

					<div class="space-y-0.5">
						<p class="px-2 pb-0.5 text-[8.5px] font-extrabold uppercase tracking-[0.1em] opacity-65" style="color: var(--ink-muted);">
							Layanan Klien
						</p>
						<a href="/order" target="_blank" rel="noopener noreferrer" onclick={closeOverlays} class="sidebar-link">
							<Globe class="h-3.5 w-3.5 shrink-0" />
							<span class="flex-1 truncate">Form Order</span>
							<ExternalLink class="h-2.5 w-2.5 shrink-0 opacity-55" />
						</a>
					</div>

					<div class="space-y-0.5">
						<p class="px-2 pb-0.5 text-[8.5px] font-extrabold uppercase tracking-[0.1em] opacity-65" style="color: var(--ink-muted);">
							Integrasi &amp; API
						</p>
						<a href="/integrations/instagram" onclick={closeOverlays} class="sidebar-link {isInstagramActive ? 'sidebar-link-active' : ''}">
							<Camera class="h-3.5 w-3.5 shrink-0" />
							<span class="truncate">Instagram</span>
						</a>
						<a href="/integrations/telegram" onclick={closeOverlays} class="sidebar-link {isTelegramActive ? 'sidebar-link-active' : ''}">
							<Send class="h-3.5 w-3.5 shrink-0" />
							<span class="truncate">Telegram Bot</span>
						</a>
						<a href="/keys" onclick={closeOverlays} class="sidebar-link {isKeysActive ? 'sidebar-link-active' : ''}">
							<KeyRound class="h-3.5 w-3.5 shrink-0" />
							<span class="truncate">API Keys</span>
						</a>
						<a href={apiDocsUrl} target="_blank" rel="noopener noreferrer" onclick={closeOverlays} class="sidebar-link">
							<BookOpen class="h-3.5 w-3.5 shrink-0" />
							<span class="flex-1 truncate">Docs API</span>
							<ExternalLink class="h-2.5 w-2.5 shrink-0 opacity-55" />
						</a>
					</div>

					<div class="space-y-0.5">
						<p class="px-2 pb-0.5 text-[8.5px] font-extrabold uppercase tracking-[0.1em] opacity-65" style="color: var(--ink-muted);">
							Pengaturan
						</p>
						<button
							type="button"
							onclick={() => {
								mobileDrawerOpen = false;
								showPasswordModal = true;
							}}
							class="sidebar-link w-full text-left"
						>
							<ShieldCheck class="h-3.5 w-3.5 shrink-0" />
							<span class="truncate">Keamanan Akun</span>
						</button>
					</div>
				</nav>
			</aside>
		</div>
	{/if}

	<!-- Right Main Column -->
	<div class="flex-1 min-w-0 flex flex-col">
		<!-- Sticky Top Utility Navbar -->
		<header
			class="h-12 sticky top-0 z-30 border-b backdrop-blur-md px-4 sm:px-6 flex items-center justify-between gap-3"
			style="background-color: color-mix(in srgb, var(--bg-canvas) 92%, transparent); border-color: var(--border-hairline);"
		>
			<!-- Left: Mobile Menu + Breadcrumb -->
			<div class="flex items-center gap-2.5 min-w-0">
				<button
					type="button"
					onclick={() => (mobileDrawerOpen = true)}
					class="lg:hidden btn-ghost p-2 shrink-0"
					aria-label="Buka menu navigasi"
				>
					<Menu class="h-4 w-4" />
				</button>

				<div class="flex items-center gap-1.5 text-xs sm:text-sm min-w-0 truncate" aria-label="Breadcrumb">
					<span class="hidden sm:inline font-medium truncate" style="color: var(--ink-muted);">
						{breadcrumb.group}
					</span>
					<ChevronRight class="hidden sm:inline h-3.5 w-3.5 shrink-0" style="color: var(--ink-muted);" />
					<span class="font-extrabold truncate" style="color: var(--ink-primary);">
						{breadcrumb.current}
					</span>
				</div>
			</div>

			<!-- Right Utility Cluster -->
			<div class="flex items-center gap-2 shrink-0">
				<!-- Top-Right Notification Bell Popover -->
				<div class="relative">
					<button
						type="button"
						onclick={() => {
							notifOpen = !notifOpen;
							if (notifOpen) inbox.refresh();
						}}
						class="btn-ghost relative px-2.5 py-2"
						aria-label="Notifikasi & laporan tim"
						aria-expanded={notifOpen}
						title="Notifikasi & Laporan Tim"
					>
						<Bell class="h-4 w-4" />
						{#if inbox.pendingCount > 0}
							<span
								class="rounded-full bg-[#FEF08A] text-[#0F172A] px-1.5 py-0.5 text-[10px] font-extrabold leading-none tabular-nums"
							>
								{inbox.pendingCount}
							</span>
						{/if}
					</button>

				</div>

				<button
					type="button"
					onclick={() => theme.toggle()}
					class="btn-ghost p-2"
					aria-label={theme.mode === 'dark' ? 'Aktifkan mode terang' : 'Aktifkan mode gelap'}
					title={theme.mode === 'dark' ? 'Light mode' : 'Dark mode'}
				>
					{#if theme.mode === 'dark'}
						<Sun class="h-4 w-4 text-[#93C5FD]" />
					{:else}
						<Moon class="h-4 w-4" />
					{/if}
				</button>

				{#if auth.user}
					<button
						type="button"
						onclick={() => (showPasswordModal = true)}
						class="btn-ghost hidden sm:inline-flex text-xs py-1.5 px-2.5"
						title="Ubah password admin"
					>
						<ShieldCheck class="h-3.5 w-3.5 text-[#2563EB] dark:text-[#93C5FD]" />
						<span class="font-bold">Executive</span>
						<span class="opacity-60 font-mono text-[10.5px] hidden md:inline">{auth.user.label}</span>
					</button>
				{/if}

				<button
					type="button"
					onclick={handleLogout}
					class="btn-ghost p-2 sm:px-3 sm:py-1.5 text-xs"
					title="Keluar"
				>
					<LogOut class="h-4 w-4" />
					<span class="hidden sm:inline">Sign Out</span>
				</button>
			</div>
		</header>

		{#if notifOpen}
			<button
				type="button"
				class="fixed inset-0 z-40 cursor-default"
				aria-label="Tutup panel notifikasi"
				onclick={() => (notifOpen = false)}
			></button>

			<div
				class="fixed right-4 sm:right-6 top-[3.25rem] z-50 w-[calc(100vw-2rem)] sm:w-96 paper-card shadow-2xl border overflow-hidden"
				style="border-color: var(--border-strong);"
				role="dialog"
				aria-label="Notifikasi dan laporan tim"
			>
				<!-- Popover Header -->
				<div
					class="px-4 py-3 border-b flex items-center justify-between gap-2"
					style="border-color: var(--border-hairline); background-color: var(--bg-elevated);"
				>
					<div class="flex items-center gap-2 min-w-0">
						<h2 class="text-xs font-extrabold uppercase tracking-[0.06em] truncate" style="color: var(--ink-primary);">
							Notifikasi &amp; Laporan Tim
						</h2>
						{#if inbox.pendingCount > 0}
							<span class="rounded-full bg-[#FEF08A] text-[#0F172A] px-1.5 py-0.5 text-[10px] font-extrabold tabular-nums">
								{inbox.pendingCount}
							</span>
						{/if}
					</div>
					<button
						type="button"
						onclick={() => inbox.refresh()}
						class="btn-ghost p-1.5"
						aria-label="Refresh notifikasi"
						title="Refresh notifikasi"
					>
						<RefreshCw class="h-3.5 w-3.5 {inbox.loading ? 'animate-spin' : ''}" />
					</button>
				</div>

				<!-- Popover Body -->
				<div class="max-h-[min(24rem,calc(100dvh-9rem))] overflow-y-auto divide-y" style="border-color: var(--border-hairline);">
					{#if popoverEntries.length === 0}
						<div class="p-6 text-center space-y-1.5">
							<CheckCircle2 class="h-7 w-7 mx-auto text-emerald-500" />
							<p class="text-xs font-bold" style="color: var(--ink-primary);">
								Semua laporan tim sudah beres di-ACC.
							</p>
							<p class="text-[11px]" style="color: var(--ink-muted);">
								Notifikasi baru dari Workers, QA, Scout, Designer, Researcher, dan Marketing akan muncul di sini.
							</p>
						</div>
					{:else}
						{#each popoverEntries as entry (entry.item.id)}
							<div class="p-3.5 flex items-start gap-2.5" style="border-color: var(--border-hairline);">
								<DivisionIcon division={entry.division} size="md" badge class="mt-0.5" />
								<div class="flex-1 min-w-0 space-y-2">
									<div class="flex items-center justify-between gap-2">
										<div class="flex flex-wrap items-center gap-1.5 min-w-0">
											<span
												class="text-[10px] font-extrabold truncate"
												style="color: {DIVISION_META[entry.division].badgeText};"
											>
												{DIVISION_META[entry.division].label}
											</span>
											<span class="rounded-full bg-[#FEF08A] text-[#0F172A] px-2 py-0.5 text-[9px] font-extrabold uppercase tracking-[0.06em]">
												{GATE_TYPE_META[entry.item.gate_type]?.badge ?? entry.item.gate_type}
											</span>
										</div>
										<span class="text-[10.5px] shrink-0" style="color: var(--ink-muted);">
											{formatRelativeTime(entry.item.created_at)}
										</span>
									</div>

									{#if entry.orderMeta}
										<div class="rounded-lg border p-2.5 space-y-1.5" style="border-color: var(--border-hairline); background-color: var(--bg-elevated);">
											<div class="flex items-center justify-between gap-2">
												<p class="text-[12.5px] font-extrabold leading-tight truncate inline-flex items-center gap-1.5 min-w-0" style="color: var(--ink-primary);">
													<User class="h-3.5 w-3.5 shrink-0" style="color: var(--accent-text);" />
													<span class="truncate">{entry.orderMeta.clientName}</span>
												</p>
												{#if entry.orderMeta.orderCode}
													<span class="font-mono text-[9.5px] font-extrabold px-1.5 py-0.5 rounded shrink-0" style="background-color: var(--bg-subtle); color: var(--ink-secondary);">
														{entry.orderMeta.orderCode}
													</span>
												{/if}
											</div>

											<div class="flex flex-col gap-1">
												<div
													class="inline-flex items-center gap-1.5 text-[11px] font-extrabold rounded px-1.5 py-0.5 w-fit max-w-full"
													style={entry.orderMeta.deadlineUrgency === 'overdue'
														? 'background-color: var(--danger-soft); color: var(--danger);'
														: entry.orderMeta.deadlineUrgency === 'soon'
															? 'background-color: rgba(245, 158, 11, 0.18); color: #B45309;'
															: 'background-color: var(--bg-subtle); color: var(--ink-primary);'}
												>
													<CalendarClock class="h-3 w-3 shrink-0" />
													<span class="truncate">
														Deadline: {entry.orderMeta.deadlineAt ? formatShortDate(entry.orderMeta.deadlineAt) : '—'}
													</span>
												</div>

												<div
													class="inline-flex items-center gap-1.5 text-[11px] font-extrabold rounded px-1.5 py-0.5 max-w-full"
													style={entry.orderMeta.hasDocx
														? 'background-color: rgba(13, 148, 136, 0.14); color: #0F766E;'
														: 'background-color: var(--accent-soft); color: var(--accent-text);'}
												>
													<FileText class="h-3 w-3 shrink-0" />
													<span class="truncate">{entry.orderMeta.documentLabel}</span>
												</div>
											</div>
										</div>
									{:else}
										<div class="space-y-0.5">
											<p class="text-xs font-extrabold leading-snug" style="color: var(--ink-primary);">
												{entry.item.title}
											</p>
										</div>
									{/if}

									<div class="space-y-0.5">
										<div class="flex items-center justify-between gap-2">
											<p class="text-[10.5px] font-semibold truncate" style="color: var(--ink-muted);">
												Dari: {formatReporterName(entry.item.created_by, entry.item.gate_type)}
											</p>
											{#if entry.item.gate_type === 'order_qa' && Array.isArray(entry.item.payload?.preview_urls) && entry.item.payload.preview_urls.length > 0}
												<span
													class="rounded px-1.5 py-0.5 text-[9.5px] font-bold shrink-0 tabular-nums"
													style="background-color: var(--bg-subtle); color: var(--ink-secondary);"
												>
													{entry.item.payload.preview_urls.length} hal preview
												</span>
											{/if}
										</div>
										<p class="text-[11px] line-clamp-2 leading-relaxed" style="color: var(--ink-secondary);">
											{entry.item.summary}
										</p>
									</div>

									<div class="flex items-center justify-end gap-1.5 pt-0.5">
										<a
											href={permissionEntityHref(entry.item.entity_type, entry.item.entity_id)}
											onclick={() => (notifOpen = false)}
											class="btn-ghost text-[11px] py-1 px-2.5"
										>
											Buka
										</a>
										<button
											type="button"
											disabled={busyNotifId === entry.item.id}
											onclick={() => handleQuickApprove(entry.item.id, entry.item.title)}
											class="btn-cobalt text-[11px] py-1 px-2.5"
										>
											<CheckCircle2 class="h-3 w-3" />
											{busyNotifId === entry.item.id ? 'ACC...' : 'ACC'}
										</button>
									</div>
								</div>
							</div>
						{/each}
					{/if}
				</div>

				<!-- Popover Footer -->
				<div
					class="px-4 py-2.5 border-t text-center"
					style="border-color: var(--border-hairline); background-color: var(--bg-elevated);"
				>
					<a
						href="/inbox"
						onclick={() => (notifOpen = false)}
						class="text-xs font-bold hover:underline"
						style="color: var(--accent-text);"
					>
						Buka Semua di Pusat Persetujuan →
					</a>
				</div>
			</div>
		{/if}

		<main class="flex-1 w-full max-w-7xl mx-auto px-4 sm:px-6 lg:px-8 py-6">
			{@render children()}
		</main>

		<footer
			class="border-t py-4 text-center text-xs"
			style="border-color: var(--border-hairline); color: var(--ink-muted);"
		>
			diformat.id • Executive Operations Console
		</footer>
	</div>
</div>

{#if showPasswordModal}
	<div class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-[#0F172A]/60 backdrop-blur-xs">
		<div class="paper-card w-full max-w-md p-6" role="dialog" aria-modal="true" aria-labelledby="pwd-modal-title">
			<div class="flex items-center justify-between mb-4">
				<h2 id="pwd-modal-title" class="text-base font-extrabold" style="color: var(--ink-primary);">
					Ubah Password Admin
				</h2>
				<button type="button" onclick={closePasswordModal} class="btn-ghost p-1.5" aria-label="Tutup">
					<X class="h-4 w-4" />
				</button>
			</div>
			<form onsubmit={handlePasswordChange} class="space-y-3.5">
				<div>
					<label for="cur-pwd" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
						Password Saat Ini
					</label>
					<input id="cur-pwd" type="password" class="archival-input" bind:value={currentPassword} required />
				</div>
				<div>
					<label for="new-pwd" class="block text-[11px] font-bold uppercase tracking-[0.08em] mb-1" style="color: var(--ink-secondary);">
						Password Baru (min 8 karakter)
					</label>
					<input id="new-pwd" type="password" minlength="8" class="archival-input" bind:value={newPassword} required />
				</div>
				<div class="flex justify-end gap-2 pt-2">
					<button type="button" onclick={closePasswordModal} class="btn-ghost">
						Batal
					</button>
					<button type="submit" class="btn-cobalt" disabled={savingPassword}>
						{savingPassword ? 'Menyimpan...' : 'Simpan Password'}
					</button>
				</div>
			</form>
		</div>
	</div>
{/if}
