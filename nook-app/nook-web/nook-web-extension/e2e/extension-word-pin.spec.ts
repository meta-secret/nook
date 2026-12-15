import { Effect } from 'effect'
import {
  measureWordPin,
  readWordPin,
  WordPinAction,
} from '../../nook-web-app/e2e/helpers/word-pin'
import { expect, test } from '@playwright/test'
import {
  EXTENSION_UNLOCK_TIMEOUT_MS,
  getServiceWorker,
  launchExtensionContext,
} from './helpers/extension-smoke-runtime'

// Generated words must stay out of Playwright's recorded browser artifacts.
test.use({ trace: 'off', screenshot: 'off', video: 'off' })

test.describe('local word PIN', () => {
  test('keeps the panel locked after a wrong PIN and unlocks with the confirmed words', async ({
    browserName,
  }, testInfo) => {
    test.skip(browserName !== 'chromium', 'Chrome extensions require Chromium')
    testInfo.setTimeout(180_000)
    await Effect.runPromise(
      Effect.acquireUseRelease(
        Effect.tryPromise(() =>
          launchExtensionContext(
            testInfo.outputPath('chromium-profile-word-pin'),
          ),
        ),
        (context) =>
          Effect.tryPromise(async () => {
            const worker = await getServiceWorker(context)
            const panel = await context.newPage()
            await panel.setViewportSize({ width: 360, height: 720 })
            await panel.goto(
              `chrome-extension://${new URL(worker.url()).host}/side-panel/index.html`,
            )
            const state = panel.getByTestId('side-panel-state')
            await expect(state).toHaveText('Not set up')
            const words = panel.getByTestId(
              'device-protection-word-pin-generated',
            )
            await expect(words).toHaveCount(0)
            await panel.getByTestId('device-protection-word-pin-setup').click()
            const pin = await readWordPin(words)
            await panel
              .getByTestId('device-protection-word-pin-continue')
              .click()
            await expect(words).toHaveCount(0)
            await pin.confirm(
              panel.getByTestId('device-protection-word-pin-confirm'),
            )
            const wait = { timeout: EXTENSION_UNLOCK_TIMEOUT_MS }
            await measureWordPin(
              panel,
              WordPinAction.ExtensionSetup,
              async () => {
                await panel
                  .getByTestId('device-protection-word-pin-enable')
                  .click()
                await expect(state).toHaveText('Unlocked', wait)
              },
            )
            await panel.getByTestId('side-panel-lock').click()
            await expect(state).toHaveText('Locked')
            await panel.reload()
            await expect(state).toHaveText('Locked')
            const input = panel.getByTestId('device-protection-word-pin-input')
            const unlock = panel.getByTestId(
              'device-protection-word-pin-unlock',
            )
            await pin.mistype(input)
            await unlock.click()
            await expect(
              panel.getByTestId('device-protection-word-pin-error'),
            ).toBeVisible(wait)
            await expect(state).toHaveText('Locked')
            await pin.confirm(input)
            await measureWordPin(
              panel,
              WordPinAction.ExtensionUnlock,
              async () => {
                await unlock.click()
                await expect(state).toHaveText('Unlocked', wait)
              },
            )
          }),
        (context) => Effect.tryPromise(() => context.close()),
      ),
    )
  })
})
