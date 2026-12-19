import { protectPassphraseArtifacts } from '../../nook-web-app/e2e/helpers/passphrase-artifacts'
import { Effect } from 'effect'
import {
  measureDevicePassphrase,
  readDevicePassphrase,
  DevicePassphraseAction,
} from '../../nook-web-app/e2e/helpers/device-passphrase'
import { expect, test } from '@playwright/test'
import {
  EXTENSION_UNLOCK_TIMEOUT_MS,
  getServiceWorker,
  launchExtensionContext,
} from './helpers/extension-smoke-runtime'

// Generated words must stay out of Playwright's recorded browser artifacts.
protectPassphraseArtifacts(test)

test.describe('local device passphrase', () => {
  test('keeps the panel locked after a wrong PIN and unlocks with the confirmed words', async ({
    browserName,
  }, testInfo) => {
    test.skip(browserName !== 'chromium', 'Chrome extensions require Chromium')
    testInfo.setTimeout(180_000)
    await Effect.runPromise(
      Effect.acquireUseRelease(
        Effect.tryPromise(() =>
          launchExtensionContext(
            testInfo.outputPath('chromium-profile-device-passphrase'),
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
              'device-protection-device-passphrase-generated',
            )
            await expect.poll(() => words.count()).toBe(0)
            await panel
              .getByTestId('device-protection-device-passphrase-setup')
              .click()
            const pin = await readDevicePassphrase(words)
            await panel
              .getByTestId('device-protection-device-passphrase-continue')
              .click()
            await expect.poll(() => words.count()).toBe(0)
            await pin.confirm(
              panel.getByTestId('device-protection-device-passphrase-confirm'),
            )
            const wait = { timeout: EXTENSION_UNLOCK_TIMEOUT_MS }
            await measureDevicePassphrase(
              panel,
              DevicePassphraseAction.ExtensionSetup,
              async () => {
                await panel
                  .getByTestId('device-protection-device-passphrase-enable')
                  .click()
                await expect(state).toHaveText('Unlocked', wait)
              },
            )
            await panel.getByTestId('side-panel-lock').click()
            await expect(state).toHaveText('Locked')
            await panel.reload()
            await expect(state).toHaveText('Locked')
            const input = panel.getByTestId(
              'device-protection-device-passphrase-input',
            )
            const unlock = panel.getByTestId(
              'device-protection-device-passphrase-unlock',
            )
            await pin.mistype(input)
            await unlock.click()
            await expect(
              panel.getByTestId('device-protection-device-passphrase-error'),
            ).toBeVisible(wait)
            await expect(state).toHaveText('Locked')
            await pin.confirmSpaced(input)
            await measureDevicePassphrase(
              panel,
              DevicePassphraseAction.ExtensionUnlock,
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
