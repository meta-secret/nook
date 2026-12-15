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
  installMockPasskeyRuntime,
  launchExtensionContext,
} from './helpers/extension-smoke-runtime'

// The toolbar button opens this page as the side panel. Playwright cannot
// reach a real side panel target, so the page runs in a tab here at the
// panel's width; the ceremony and its Rust/WASM calls are the real ones.
test('blocks unsupported setup, then creates, locks and unlocks with a passkey', async ({
  browserName,
}, testInfo) => {
  test.skip(browserName !== 'chromium', 'Chrome extensions require Chromium')

  const context = await launchExtensionContext(
    testInfo.outputPath('chromium-profile-side-panel'),
  )
  await context.addInitScript(installMockPasskeyRuntime)

  try {
    const worker = await getServiceWorker(context)
    const extensionId = new URL(worker.url()).host
    const panel = await context.newPage()
    await panel.setViewportSize({ width: 360, height: 720 })
    await panel.goto(`chrome-extension://${extensionId}/side-panel/index.html`)

    const state = panel.getByTestId('side-panel-state')
    await expect(state).toHaveText('Not set up')
    // Setup starts with an existing passkey; creating one is a choice.
    await expect(
      panel.getByTestId('device-protection-use-existing-choice'),
    ).toHaveText('Use my passkey')
    await panel.getByTestId('device-protection-create-new-choice').click()
    const create = panel.getByTestId('device-protection-setup-btn')
    await panel.evaluate(() =>
      localStorage.setItem('nook_e2e_passkey_mode', 'unavailable'),
    )
    await create.click()
    await expect(panel.getByTestId('device-protection-error')).toHaveText(
      'Nook requires a passkey with PRF support. Use a compatible browser and passkey provider.',
    )
    await expect(state).toHaveText('Not set up')
    await expect(panel.locator('input[type="password"]')).toHaveCount(0)
    await expect(create).toBeVisible()
    await panel.evaluate(() => localStorage.removeItem('nook_e2e_passkey_mode'))
    await create.click()
    await expect(state).toHaveText('Unlocked')

    await panel.getByTestId('side-panel-lock').click()
    await expect(state).toHaveText('Locked')
    await expect(panel.getByTestId('side-panel-lock')).toHaveCount(0)
    const unlock = panel.getByTestId('device-protection-unlock-btn')
    await expect(unlock).toBeFocused()
    await unlock.click()
    await expect(state).toHaveText('Unlocked')
    await expect(panel.getByTestId('side-panel-lock')).toBeVisible()
    expect(
      await panel.evaluate(() => document.documentElement.scrollWidth),
    ).toBeLessThanOrEqual(360)
  } finally {
    await context.close()
  }
})

/** A browser that holds no Nook passkey: every picker is closed without one.
 * Each request's prompt mode is recorded on the page root; only the plain
 * picker is allowed, since Brave crashes on an immediate request. */
function installPasskeyLookupRefused(): void {
  if (globalThis.location?.protocol !== 'chrome-extension:') return
  const prompts: string[] = []
  Object.defineProperty(navigator.credentials, 'get', {
    configurable: true,
    value: async (options: CredentialRequestOptions) => {
      const mode: unknown = Reflect.get(options, 'uiMode')
      prompts.push(typeof mode === 'string' ? mode : 'picker')
      document.documentElement.dataset.nookPasskeyPrompts = prompts.join(' ')
      throw new DOMException('No passkey for this request.', 'NotAllowedError')
    },
  })
}

test('a passkey lookup without result offers creating one or looking elsewhere', async ({
  browserName,
}, testInfo) => {
  test.skip(browserName !== 'chromium', 'Chrome extensions require Chromium')

  const context = await launchExtensionContext(
    testInfo.outputPath('chromium-profile-side-panel-not-found'),
  )
  await context.addInitScript(installPasskeyLookupRefused)

  try {
    const worker = await getServiceWorker(context)
    const extensionId = new URL(worker.url()).host
    const panel = await context.newPage()
    await panel.setViewportSize({ width: 360, height: 720 })
    await panel.goto(`chrome-extension://${extensionId}/side-panel/index.html`)
    const prompts = panel.locator('html')

    // First run: an existing passkey and a new one, side by side.
    await expect(
      panel.getByTestId('device-protection-create-new-choice'),
    ).toHaveText('Create a new passkey')
    await panel.getByTestId('device-protection-use-existing-choice').click()

    // The picker closed without a passkey: the card says so and offers
    // what to do next instead of the same button again.
    const title = panel.getByTestId('device-protection-title')
    await expect(title).toHaveText("Didn't find your passkey?")
    await expect(prompts).toHaveAttribute('data-nook-passkey-prompts', 'picker')
    // Creating is the way on, so its button is here at once, not behind
    // another choice.
    const create = panel.getByTestId('device-protection-setup-btn')
    await expect(create).toHaveText('Create passkey')
    await expect(create).toBeFocused()
    await expect(
      panel.getByTestId('device-protection-create-new-choice'),
    ).toHaveCount(0)
    await expect(panel.getByTestId('device-protection-error')).toHaveCount(0)

    // Looking again opens the same picker; closing it stays and says so.
    await panel.getByTestId('device-protection-use-existing-choice').click()
    await expect(panel.getByTestId('device-protection-error')).toHaveText(
      "Your passkey wasn't used: the prompt was closed, timed out, or couldn't find it. Try again.",
    )
    await expect(prompts).toHaveAttribute(
      'data-nook-passkey-prompts',
      'picker picker',
    )
    await expect(title).toHaveText("Didn't find your passkey?")

    // The passkey's options sit beside the button on the same step.
    await panel.locator('summary', { hasText: 'Options' }).click()
    await expect(
      panel.getByTestId('device-mode-select').locator('[aria-checked="true"]'),
    ).toHaveText('Standard')
    await expect(title).toHaveText("Didn't find your passkey?")
  } finally {
    await context.close()
  }
})

test.describe('local word PIN', () => {
  test.use({ trace: 'off', screenshot: 'off', video: 'off' })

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
