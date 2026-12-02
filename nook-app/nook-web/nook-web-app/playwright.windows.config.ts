import { defineConfig, type PlaywrightTestConfig } from '@playwright/test'
import { localS3WebServer } from '../nook-web-extension/scripts/local-s3'
import { windowsFailureTrace } from '../nook-web-shared/config/windows-failure-trace'
import sharedConfig from './playwright.config'

type WindowsOutputDirectoryConfig = Pick<PlaywrightTestConfig, 'outputDir'>

class WindowsAppConfig {
  constructor(private readonly environment: NodeJS.ProcessEnv) {}

  buildOutputDirectory(): WindowsOutputDirectoryConfig {
    const outputDir = this.environment.PLAYWRIGHT_OUTPUT_DIR
    if (typeof outputDir === 'string') return { outputDir }
    return {}
  }

  static readonly value: PlaywrightTestConfig = {
    ...sharedConfig,
    ...new WindowsAppConfig(process.env).buildOutputDirectory(),
    reporter: [['line'], ['html', { open: 'never' }], ['json']],
    use: {
      ...sharedConfig.use,
      channel: 'msedge',
      trace: windowsFailureTrace,
      screenshot: 'only-on-failure',
      launchOptions: {},
    },
    webServer: [
      {
        command:
          'bun x --no-install vite preview --host 127.0.0.1 --port 5173 --strictPort',
        url: 'http://127.0.0.1:5173',
        reuseExistingServer: false,
        timeout: 120_000,
      },
      ...(process.env.E2E_SUITE === 'unstable' ? [localS3WebServer(true)] : []),
    ],
  }
}

export default defineConfig(WindowsAppConfig.value)
