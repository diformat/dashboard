<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { getApiBaseUrl, setApiBaseUrlOverride, api } from '#lib/api.ts';
	import { auth } from '#lib/stores/auth.svelte.ts';
	import { theme } from '#lib/stores/theme.svelte.ts';
	import DiformatLogo from '#lib/components/DiformatLogo.svelte';
	import { Lock, Sun, Moon, Server, ArrowRight, ChevronDown, ChevronUp } from 'lucide-svelte';

	let username = $state('admin');
	let password = $state('');
	let submitting = $state(false);
	let errorMsg = $state('');

	let showServerConfig = $state(false);
	let serverUrl = $state('');
	let serverStatus = $state<'idle' | 'ok' | 'err'>('idle');
	let storageMode = $state('');

	onMount(async () => {
		theme.init();
		serverUrl = getApiBaseUrl();
		await auth.init();
		if (auth.user) {
			goto('/', { replaceState: true });
			return;
		}
		checkHealth();
	});

	async function checkHealth() {
		try {
			const res = await api.health();
			serverStatus = res.status === 'ok' ? 'ok' : 'err';
			storageMode = res.storage_backend;
		} catch {
			serverStatus = 'err';
			storageMode = '';
		}
	}

	async function applyServerUrl() {
		setApiBaseUrlOverride(serverUrl);
		serverUrl = getApiBaseUrl();
		await checkHealth();
	}

	async function handleLogin(e: SubmitEvent) {
		e.preventDefault();
		errorMsg = '';
		submitting = true;
		try {
			await auth.login(username.trim(), password);
			goto('/', { replaceState: true });
		} catch (err) {
			errorMsg = err instanceof Error ? err.message : 'Login gagal. Periksa username & password.';
		} finally {
			submitting = false;
		}
	}
</script>

<svelte:head>
	<title>Sign In — diformat.id Dashboard</title>
</svelte:head>

<div class="min-h-screen flex flex-col items-center justify-center px-4 py-10 relative" style="background-color: var(--bg-canvas);">
	<div class="absolute top-5 right-5">
		<button
			type="button"
			onclick={() => theme.toggle()}
			class="btn-ghost p-2.5"
			aria-label="Toggle tema"
		>
			{#if theme.mode === 'dark'}
				<Sun class="h-4 w-4 text-amber-400" />
			{:else}
				<Moon class="h-4 w-4" />
			{/if}
		</button>
	</div>

	<div class="w-full max-w-md">
		<!-- Archival Folder Tab Header -->
		<div class="flex items-end px-4">
			<div
				class="inline-flex items-center gap-2 rounded-t-xl border border-b-0 px-4 py-2 text-[11px] font-bold uppercase tracking-widest"
				style="background-color: var(--bg-surface); border-color: var(--border-hairline); color: var(--accent-text);"
			>
				<span class="h-2 w-2 rounded-xs bg-amber-500"></span>
				Archival Access
			</div>
		</div>

		<div class="paper-card rounded-tl-none p-7 sm:p-8">
			<div class="mb-6">
				<DiformatLogo variant="full" size="lg" />
				<h1 class="mt-4 text-xl font-extrabold tracking-tight" style="color: var(--ink-primary);">
					Carousel & Agent Workbench
				</h1>
				<p class="mt-1 text-sm" style="color: var(--ink-muted);">
					Masuk sebagai admin untuk mengelola antrean konten Instagram & Bearer API Keys.
				</p>
			</div>

			{#if errorMsg}
				<div
					class="mb-4 rounded-xl border px-3.5 py-2.5 text-sm font-medium"
					style="background-color: var(--danger-soft); color: var(--danger); border-color: color-mix(in srgb, var(--danger) 30%, transparent);"
				>
					{errorMsg}
				</div>
			{/if}

			<form onsubmit={handleLogin} class="space-y-4">
				<div>
					<label for="login-username" class="block text-xs font-bold uppercase tracking-wider mb-1.5" style="color: var(--ink-secondary);">
						Username
					</label>
					<input
						id="login-username"
						type="text"
						class="archival-input"
						autocomplete="username"
						bind:value={username}
						required
					/>
				</div>

				<div>
					<label for="login-password" class="block text-xs font-bold uppercase tracking-wider mb-1.5" style="color: var(--ink-secondary);">
						Password
					</label>
					<input
						id="login-password"
						type="password"
						class="archival-input"
						autocomplete="current-password"
						placeholder="••••••••"
						bind:value={password}
						required
					/>
				</div>

				<button type="submit" class="btn-amber w-full py-2.5 text-sm" disabled={submitting}>
					<Lock class="h-4 w-4" />
					{submitting ? 'Memverifikasi...' : 'Masuk ke Dashboard'}
					<ArrowRight class="h-4 w-4" />
				</button>
			</form>

			<!-- Server Connection Status / Dev Override -->
			<div class="mt-6 pt-4 border-t" style="border-color: var(--border-hairline);">
				<button
					type="button"
					onclick={() => (showServerConfig = !showServerConfig)}
					class="w-full flex items-center justify-between text-xs font-medium cursor-pointer"
					style="color: var(--ink-muted);"
				>
					<span class="inline-flex items-center gap-2 min-w-0">
						<span class="h-2 w-2 rounded-full shrink-0 {serverStatus === 'ok' ? 'bg-emerald-500' : serverStatus === 'err' ? 'bg-red-500' : 'bg-amber-400'}"></span>
						<span class="truncate font-mono">{serverUrl}</span>
						{#if storageMode}
							<span class="uppercase text-[10px] px-1.5 py-0.5 rounded font-bold" style="background-color: var(--bg-subtle); color: var(--ink-secondary);">
								{storageMode}
							</span>
						{/if}
					</span>
					{#if showServerConfig}
						<ChevronUp class="h-3.5 w-3.5 shrink-0" />
					{:else}
						<ChevronDown class="h-3.5 w-3.5 shrink-0" />
					{/if}
				</button>

				{#if showServerConfig}
					<div class="mt-3 space-y-2">
						<label for="api-url-input" class="block text-[11px] font-bold uppercase tracking-wider" style="color: var(--ink-secondary);">
							API Server URL
						</label>
						<div class="flex gap-2">
							<input
								id="api-url-input"
								type="url"
								class="archival-input font-mono text-xs py-2"
								placeholder="https://api.diformat.id"
								bind:value={serverUrl}
							/>
							<button type="button" onclick={applyServerUrl} class="btn-ghost text-xs shrink-0 px-3">
								<Server class="h-3.5 w-3.5" />
								Simpan
							</button>
						</div>
					</div>
				{/if}
			</div>
		</div>
	</div>
</div>
