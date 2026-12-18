import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vitest/config';
import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';

// The Sameframe server (Rust) listens here during development; Vite proxies /api to it,
// including the room WebSocket upgrades.
const API_TARGET = process.env.SAMEFRAME_API ?? 'http://127.0.0.1:8080';

export default defineConfig({
	plugins: [
		tailwindcss(),
		sveltekit({
			compilerOptions: {
				// Force runes mode for the project, except for libraries. Can be removed in svelte 6.
				runes: ({ filename }) =>
					filename.split(/[/\\]/).includes('node_modules') ? undefined : true
			},
			// Pure SPA: every route is rendered in the browser from build/index.html.
			adapter: adapter({
				pages: 'build',
				assets: 'build',
				fallback: 'index.html',
				precompress: true,
				strict: true
			})
		})
	],
	server: {
		port: 5173,
		strictPort: true,
		proxy: {
			'/api': { target: API_TARGET, changeOrigin: false, ws: true }
		}
	},
	preview: {
		port: 4173,
		strictPort: true,
		proxy: {
			'/api': { target: API_TARGET, changeOrigin: false, ws: true }
		}
	},
	build: {
		target: 'es2022',
		reportCompressedSize: true
	},
	test: {
		expect: { requireAssertions: true },
		projects: [
			{
				extends: './vite.config.ts',
				test: {
					name: 'unit',
					environment: 'node',
					include: ['src/**/*.{test,spec}.{js,ts}'],
					exclude: ['src/**/*.svelte.{test,spec}.{js,ts}']
				}
			}
		]
	}
});
