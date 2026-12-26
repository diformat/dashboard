import tailwindcss from '@tailwindcss/vite';
import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig, loadEnv } from 'vite';

export default defineConfig(({ mode }) => {
	const env = loadEnv(mode, '.', 'VITE_');
	const backendTarget = env.VITE_BACKEND_TARGET || 'http://127.0.0.1:8080';

	return {
		plugins: [
			tailwindcss(),
			sveltekit({
				compilerOptions: {
					runes: ({ filename }) =>
						filename.split(/[/\\]/).includes('node_modules') ? undefined : true
				},
				adapter: adapter({
					pages: 'build',
					assets: 'build',
					fallback: 'index.html',
					precompress: false,
					strict: true
				})
			})
		],
		server: {
			allowedHosts: true,
			proxy: {
				'/api': {
					target: backendTarget,
					changeOrigin: true
				},
				'/health': {
					target: backendTarget,
					changeOrigin: true
				},
				'/docs': {
					target: backendTarget,
					changeOrigin: true
				},
				'/openapi.json': {
					target: backendTarget,
					changeOrigin: true
				},
				'/media': {
					target: backendTarget,
					changeOrigin: true
				}
			}
		}
	};
});
