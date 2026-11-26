import { defineConfig } from '@playwright/test';

const PORT = 4173;
const viewports = {
	'360': { width: 360, height: 740 },
	'390': { width: 390, height: 844 },
	'768': { width: 768, height: 1024 },
	'1280': { width: 1280, height: 800 }
};

/** Runs against the production build; the API is mocked per test (no backend needed). */
export default defineConfig({
	testDir: 'e2e',
	testMatch: '**/*.spec.ts',
	fullyParallel: true,
	reporter: [['list']],
	use: { baseURL: `http://localhost:${PORT}`, trace: 'retain-on-failure', acceptDownloads: true },
	projects: Object.entries(viewports).map(([name, viewport]) => ({
		name,
		use: { browserName: 'chromium', viewport, hasTouch: viewport.width < 900, isMobile: false }
	})),
	webServer: {
		command: `npm run build && npm run preview -- --port ${PORT} --strictPort`,
		url: `http://localhost:${PORT}/login`,
		reuseExistingServer: true,
		timeout: 180_000
	}
});
