import { defineConfig } from '@playwright/test';

// The app's window, in a browser: the built single-page app, with Tauri's IPC stubbed
// in each test (the Rust side has its own tests).
// On CI (a slower machine, every test file at once): more time a test, and a test that
// times out tries again (twice) before it counts as failed.
export default defineConfig({
	testDir: 'e2e',
	testMatch: '**/*.e2e.ts',
	timeout: process.env.CI ? 60_000 : 30_000,
	retries: process.env.CI ? 2 : 0,
	use: { baseURL: 'http://localhost:4174' },
	webServer: {
		command: 'pnpm build && pnpm exec vite preview --port 4174 --strictPort',
		url: 'http://localhost:4174',
		reuseExistingServer: !process.env.CI,
		timeout: 180_000
	}
});
