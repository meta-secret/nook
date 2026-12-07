import { expect, test } from '@playwright/test'
import {
  getServiceWorker,
  launchExtensionContext,
} from './helpers/extension-smoke-runtime'
import { installForcePinDeviceProtection } from './helpers/pin-device'
import { MOCK_AUTH_DEFAULT_PIN } from './mock-auth'

// The toolbar button opens this page as the side panel. Playwright cannot
// reach a real side panel target, so the page runs in a tab here at the
// panel's width; the ceremony and its Rust/WASM calls are the real ones.
test('sets up, locks and unlocks a PIN key in place in the side panel', async ({
  browserName,
}, testInfo) => {
  test.skip(browserName !== 'chromium', 'Chrome extensions require Chromium')

  const context = await launchExtensionContext(
    testInfo.outputPath('chromium-profile-side-panel'),
  )
  await context.addInitScript(installForcePinDeviceProtection)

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
    await panel.getByTestId('device-protection-setup-btn').click()
    // This profile has no passkeys, so the same ceremony offers the PIN.
    await expect(panel.getByTestId('device-protection-error')).toHaveText(
      "Passkeys are unavailable in this browser profile. Use a local PIN or passphrase to protect this browser's key.",
    )
    await panel
      .getByTestId('device-protection-pin-input')
      .fill(MOCK_AUTH_DEFAULT_PIN)
    await panel
      .getByTestId('device-protection-pin-confirm')
      .fill(MOCK_AUTH_DEFAULT_PIN)
    await panel.getByTestId('device-protection-pin-setup-btn').click()
    await expect(state).toHaveText('Unlocked')

    await panel.getByTestId('side-panel-lock').click()
    await expect(state).toHaveText('Locked')
    await expect(panel.getByTestId('side-panel-lock')).toHaveCount(0)
    const pin = panel.getByTestId('device-protection-pin-unlock-input')
    await expect(pin).toBeFocused()

    await pin.fill('000000-wrong')
    await pin.press('Enter')
    await expect(panel.getByTestId('device-protection-error')).toHaveText(
      'The PIN or passphrase did not unlock this browser. Check it and try again.',
    )
    await expect(pin).toHaveAttribute('aria-invalid', 'true')
    // The PIN lives only for the try that used it.
    await expect(pin).toHaveValue('')
    await expect(pin).toBeFocused()

    await pin.fill(MOCK_AUTH_DEFAULT_PIN)
    await pin.press('Enter')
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

    await expect(panel.getByTestId('device-mode-select')).toBeHidden()
    await panel.locator('summary', { hasText: 'Advanced settings' }).click()
    const standard = panel.getByRole('radio', { name: 'Standard', exact: true })
    const highSecurity = panel.getByRole('radio', {
      name: 'High security',
      exact: true,
    })
    await expect(standard).toBeChecked()
    await standard.press('ArrowRight')
    await expect(highSecurity).toBeChecked()
    await expect(highSecurity).toBeFocused()
    const option = panel.locator('.mode-choice').filter({ has: highSecurity })
    const focusedFill = await option.evaluate(
      (label) => getComputedStyle(label).backgroundColor,
    )
    await expect(option).toHaveCSS('border-top-width', '0px')
    await expect(highSecurity).toHaveCSS('outline-style', 'none')
    await highSecurity.press('Tab')
    await expect(highSecurity).toBeChecked()
    await expect(option).not.toHaveCSS('background-color', focusedFill)
    await highSecurity.press('ArrowLeft')
    await expect(standard).toBeChecked()
    await panel.emulateMedia({ forcedColors: 'active' })
    await standard.press('Tab')
    const chosenMark = await standard.evaluate((radio) => ({
      fill: getComputedStyle(radio).backgroundColor,
      mark: getComputedStyle(radio, '::before').backgroundColor,
    }))
    expect(chosenMark.mark).not.toBe(chosenMark.fill)
    await expect(title).toHaveText("Didn't find your passkey?")
  } finally {
    await context.close()
  }
})
