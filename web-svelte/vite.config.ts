import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vitest/config';

const API_TARGET = process.env.FACTURAS_API_URL ?? 'http://localhost:8080';

export default defineConfig({
	plugins: [
		sveltekit({
			compilerOptions: {
				// Force runes mode for the project, except for libraries. Can be removed in svelte 6.
				runes: ({ filename }) =>
					filename.split(/[/\\]/).includes('node_modules') ? undefined : true
			},
			// Single page app: every unknown path is served the fallback shell.
			adapter: adapter({ pages: 'build', assets: 'build', fallback: '200.html' })
		})
	],
	server: {
		port: 8081,
		proxy: {
			'/api': { target: API_TARGET, changeOrigin: true }
		}
	},
	preview: {
		port: 8081,
		proxy: {
			'/api': { target: API_TARGET, changeOrigin: true }
		}
	},
	test: {
		include: ['src/**/*.test.ts']
	}
});
