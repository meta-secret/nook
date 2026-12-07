import { defineConfig } from '@playwright/test'
import { availableParallelism } from 'node:os'
import playwrightGates from './playwright.gates.json' with { type: 'json' }

const chromiumExecutablePath = ((v) => (v ? v : ''))(
  process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH?.trim(),
)

const commonEnvironment = {
  VITE_E2E_EXPOSE_VAULT: 'true',
  VITE_VAULT_IDLE_TIMEOUT_MS: '300000',
  VITE_VAULT_IDLE_WARNING_MS: '0',
}

export default defineConfig({
  testDir: 'e2e',
  testMatch: playwrightGates.isolation.map((file) => `**/${file}`),
  // Runs after the main suite in the same job; its own folder keeps the main
  // suite's failure diagnostics for upload.
  outputDir: 'test-results/isolation',
  timeout: 90_000,
  // Each test owns its browser state; use this process's available CPUs.
  workers: availableParallelism(),
  reporter: process.env.CI ? 'line' : 'list',
  use: {
    trace: 'on-first-retry',
    launchOptions: {
      ...(chromiumExecutablePath
        ? { executablePath: chromiumExecutablePath }
        : {}),
    },
  },
  webServer: [
    {
      command: 'bun run dev -- --host 127.0.0.1 --port 5174',
      cwd: '../nook-vault-simple',
      url: 'http://127.0.0.1:5174',
      reuseExistingServer: !process.env.CI,
      env: commonEnvironment,
    },
    {
      command: 'bun run dev -- --host 127.0.0.1 --port 5175',
      cwd: '../nook-vault-sentinel',
      url: 'http://127.0.0.1:5175',
      reuseExistingServer: !process.env.CI,
      env: commonEnvironment,
    },
    {
      command:
        'bun run dev -- --config vite.next-format-test.config.ts --host 127.0.0.1 --port 5176',
      cwd: '../nook-vault-simple',
      url: 'http://127.0.0.1:5176',
      reuseExistingServer: !process.env.CI,
      env: commonEnvironment,
    },
  ],
  projects: [
    {
      name: 'simple-isolation',
      use: { baseURL: 'http://127.0.0.1:5174' },
    },
    {
      name: 'simple-next-format',
      testMatch: '**/vault-migration.spec.ts',
      use: { baseURL: 'http://127.0.0.1:5176' },
    },
    {
      name: 'sentinel-isolation',
      use: { baseURL: 'http://127.0.0.1:5175' },
    },
    {
      // The unified and Simple apps never offer Sentinel; its creation and
      // ceremony tests run here, against the Sentinel app itself.
      name: 'sentinel-app',
      testMatch: [
        '**/vault-architecture-modes.spec.ts',
        '**/device-key-protection.spec.ts',
        '**/sentinel-unlock-ceremony.spec.ts',
      ],
      grep: /@sentinel/,
      use: { baseURL: 'http://127.0.0.1:5175' },
    },
  ],
})
