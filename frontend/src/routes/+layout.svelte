<script lang="ts">
	import './layout.css';
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import { auth } from '#lib/stores/auth.svelte.ts';
	import { theme } from '#lib/stores/theme.svelte.ts';
	import AppShell from '#lib/components/AppShell.svelte';
	import ToastHost from '#lib/components/ToastHost.svelte';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	const isPublicRoute = $derived(
		page.url.pathname.startsWith('/login') ||
			page.url.pathname === '/order' ||
			page.url.pathname.startsWith('/order/')
	);

	onMount(async () => {
		theme.init();
		if (isPublicRoute) {
			await auth.init();
			return;
		}
		await auth.init();
		if (!auth.user) {
			goto('/login', { replaceState: true });
		}
	});

	$effect(() => {
		if (auth.initialized && !auth.user && !isPublicRoute) {
			goto('/login', { replaceState: true });
		}
	});
</script>

<svelte:head>
	<title>diformat.id — Operations &amp; Content Dashboard</title>
</svelte:head>

{#if isPublicRoute}
	{@render children()}
{:else if !auth.initialized || auth.loading}
	<div class="min-h-screen flex items-center justify-center" style="background-color: var(--bg-canvas); color: var(--ink-muted);">
		<div class="text-sm font-semibold animate-pulse">Memuat workspace diformat.id...</div>
	</div>
{:else if auth.user}
	<AppShell>
		{@render children()}
	</AppShell>
{/if}

<ToastHost />
