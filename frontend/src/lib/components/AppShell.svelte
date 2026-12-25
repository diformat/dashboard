<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import { api, getApiBaseUrl } from '#lib/api.ts';
	import { auth } from '#lib/stores/auth.svelte.ts';
	import { inbox } from '#lib/stores/inbox.svelte.ts';
	import { theme } from '#lib/stores/theme.svelte.ts';
	import { toast } from '#lib/stores/toast.svelte.ts';
	import DiformatLogo from './DiformatLogo.svelte';
	import {
		Layers,
		Inbox,
		FileText,
		Lightbulb,
		KeyRound,
		BookOpen,
		Sun,
		Moon,
		LogOut,
		ShieldCheck,
		X
	} from 'lucide-svelte';
	import type { Snippet } from 'svelte';

	interface Props {
		children: Snippet;
	}

	let { children }: Props = $props();

	let showPasswordModal = $state(false);
	let currentPassword = $state('');
	let newPassword = $state('');
	let savingPassword = $state(false);

	const apiDocsUrl = $derived(`${getApiBaseUrl()}/docs`);
	const pathname = $derived(page.url.pathname);

	onMount(() => {
		if (auth.user) {
			inbox.refresh();
		}
	});

	function handleLogout() {
		auth.logout();
		goto('/login');
	}

	async function handlePasswordChange(e: SubmitEvent) {
		e.preventDefault();
		savingPassword = true;
		try {
			await api.changePassword(currentPassword, newPassword);
			toast.success('Password admin berhasil diperbarui');
			currentPassword = '';
			newPassword = '';
			showPasswordModal = false;
		} catch (err) {
			toast.error(err instanceof Error ? err.message : 'Gagal mengganti password');
		} finally {
			savingPassword = false;
		}
	}
</script>

<div class="min-h-screen flex flex-col">
	<header
		class="sticky top-0 z-30 border-b backdrop-blur-md"
		style="background-color: color-mix(in srgb, var(--bg-canvas) 90%, transparent); border-color: var(--border-hairline);"
	>
		<div class="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8 h-16 flex items-center justify-between gap-4">
			<div class="flex items-center gap-5 min-w-0">
				<a href="/" class="shrink-0 focus:outline-none">
					<DiformatLogo variant="full" size="md" />
				</a>

				<nav class="hidden lg:flex items-center gap-1" aria-label="Navigasi utama">
					<a
						href="/"
						class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-sm font-semibold transition-colors whitespace-nowrap"
						style={pathname === '/' || pathname.startsWith('/carousels')
							? 'background-color: var(--accent-soft); color: var(--accent-text);'
							: 'color: var(--ink-secondary);'}
					>
						<Layers class="h-4 w-4" />
						Queue
					</a>
					<a
						href="/orders"
						class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-sm font-semibold transition-colors whitespace-nowrap"
						style={pathname.startsWith('/orders')
							? 'background-color: var(--accent-soft); color: var(--accent-text);'
							: 'color: var(--ink-secondary);'}
					>
						<FileText class="h-4 w-4" />
						Orders &amp; Docs
					</a>
					<a
						href="/inbox"
						class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-sm font-semibold transition-colors whitespace-nowrap"
						style={pathname.startsWith('/inbox')
							? 'background-color: var(--accent-soft); color: var(--accent-text);'
							: 'color: var(--ink-secondary);'}
					>
						<Inbox class="h-4 w-4" />
						Inbox
						{#if inbox.pendingCount > 0}
							<span class="rounded-full bg-[#FEF08A] text-[#0F172A] px-1.5 py-0.5 text-[10px] font-extrabold leading-none tabular-nums">
								{inbox.pendingCount}
							</span>
						{/if}
					</a>
					<a
						href="/research"
						class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-sm font-semibold transition-colors whitespace-nowrap"
						style={pathname.startsWith('/research')
							? 'background-color: var(--accent-soft); color: var(--accent-text);'
							: 'color: var(--ink-secondary);'}
					>
						<Lightbulb class="h-4 w-4" />
						Research &amp; Ide
					</a>
					<a
						href="/keys"
						class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-sm font-semibold transition-colors whitespace-nowrap"
						style={pathname.startsWith('/keys')
							? 'background-color: var(--accent-soft); color: var(--accent-text);'
							: 'color: var(--ink-secondary);'}
					>
						<KeyRound class="h-4 w-4" />
						API Keys
					</a>
					<a
						href={apiDocsUrl}
						target="_blank"
						rel="noopener noreferrer"
						class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-sm font-semibold transition-colors hover:opacity-80 whitespace-nowrap"
						style="color: var(--ink-secondary);"
					>
						<BookOpen class="h-4 w-4" />
						Docs
					</a>
				</nav>
			</div>

			<div class="flex items-center gap-2">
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
						<span>{auth.user.label}</span>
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
		</div>

		<!-- Tablet / Mobile Navigation Strip -->
		<div class="lg:hidden flex items-center gap-1 px-4 pb-2.5 overflow-x-auto no-scrollbar">
			<a
				href="/"
				class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1 text-xs font-semibold shrink-0"
				style={pathname === '/' || pathname.startsWith('/carousels')
					? 'background-color: var(--accent-soft); color: var(--accent-text);'
					: 'color: var(--ink-secondary);'}
			>
				<Layers class="h-3.5 w-3.5" />
				Queue
			</a>
			<a
				href="/orders"
				class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1 text-xs font-semibold shrink-0"
				style={pathname.startsWith('/orders')
					? 'background-color: var(--accent-soft); color: var(--accent-text);'
					: 'color: var(--ink-secondary);'}
			>
				<FileText class="h-3.5 w-3.5" />
				Orders &amp; Docs
			</a>
			<a
				href="/inbox"
				class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1 text-xs font-semibold shrink-0"
				style={pathname.startsWith('/inbox')
					? 'background-color: var(--accent-soft); color: var(--accent-text);'
					: 'color: var(--ink-secondary);'}
			>
				<Inbox class="h-3.5 w-3.5" />
				Inbox
				{#if inbox.pendingCount > 0}
					<span class="rounded-full bg-[#FEF08A] text-[#0F172A] px-1.5 py-0.5 text-[10px] font-extrabold leading-none tabular-nums">
						{inbox.pendingCount}
					</span>
				{/if}
			</a>
			<a
				href="/research"
				class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1 text-xs font-semibold shrink-0"
				style={pathname.startsWith('/research')
					? 'background-color: var(--accent-soft); color: var(--accent-text);'
					: 'color: var(--ink-secondary);'}
			>
				<Lightbulb class="h-3.5 w-3.5" />
				Research &amp; Ide
			</a>
			<a
				href="/keys"
				class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1 text-xs font-semibold shrink-0"
				style={pathname.startsWith('/keys')
					? 'background-color: var(--accent-soft); color: var(--accent-text);'
					: 'color: var(--ink-secondary);'}
			>
				<KeyRound class="h-3.5 w-3.5" />
				API Keys
			</a>
			<a
				href={apiDocsUrl}
				target="_blank"
				rel="noopener noreferrer"
				class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1 text-xs font-semibold shrink-0"
				style="color: var(--ink-secondary);"
			>
				<BookOpen class="h-3.5 w-3.5" />
				Docs
			</a>
		</div>
	</header>

	<main class="flex-1 mx-auto w-full max-w-7xl px-4 sm:px-6 lg:px-8 py-7">
		{@render children()}
	</main>

	<footer class="border-t py-4 text-center text-xs" style="border-color: var(--border-hairline); color: var(--ink-muted);">
		diformat.id • Cobalt Fold Workbench — Rust Axum + SQLite + Cloudflare R2
	</footer>
</div>

{#if showPasswordModal}
	<div class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-[#0F172A]/60 backdrop-blur-xs">
		<div class="paper-card w-full max-w-md p-6" role="dialog" aria-modal="true" aria-labelledby="pwd-modal-title">
			<div class="flex items-center justify-between mb-4">
				<h2 id="pwd-modal-title" class="text-base font-extrabold" style="color: var(--ink-primary);">
					Ubah Password Admin
				</h2>
				<button type="button" onclick={() => (showPasswordModal = false)} class="btn-ghost p-1.5" aria-label="Tutup">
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
					<button type="button" onclick={() => (showPasswordModal = false)} class="btn-ghost">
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
