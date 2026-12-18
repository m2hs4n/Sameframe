/**
 * End-to-end tests against a running Sameframe (Vite dev server + backend).
 *
 *   E2E_BASE_URL=http://localhost:5174 E2E_MEDIA_URL=http://127.0.0.1:18181 \
 *   E2E_MEDIA_DIR=/path/to/media npm run test:e2e
 *
 * See room-sync.spec.ts for every variable. Uses the system Google Chrome (the bundled
 * Chromium lacks H.264, and its download is often blocked).
 */
import { defineConfig } from '@playwright/test';

export default defineConfig({
	testDir: '.',
	timeout: 240_000,
	expect: { timeout: 10_000 },
	fullyParallel: false,
	workers: 1,
	retries: 0,
	reporter: [['list']],
	use: {
		baseURL: process.env.E2E_BASE_URL ?? 'http://localhost:5174',
		channel: 'chrome',
		headless: process.env.E2E_HEADED !== '1',
		launchOptions: {
			args: [
				'--autoplay-policy=no-user-gesture-required',
				'--mute-audio',
				// Calls: a synthetic camera / microphone, granted without a prompt.
				'--use-fake-device-for-media-stream',
				'--use-fake-ui-for-media-stream',
				'--disable-gpu',
				'--disable-dev-shm-usage'
			]
		},
		trace: 'retain-on-failure'
	},
	outputDir: process.env.E2E_OUTPUT_DIR ?? '../../test-results'
});
