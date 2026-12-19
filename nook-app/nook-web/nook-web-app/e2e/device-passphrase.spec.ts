import { Effect } from 'effect'
import {
  measureDevicePassphrase,
  readDevicePassphrase,
  DevicePassphraseAction,
} from './helpers/device-passphrase'
import { expect, test } from './fixtures'
import {
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  expectFirstVaultOpen,
  openStoreId,
  openVaultPage,
  openVaultPanelAndUnlock,
  openVaultRow,
} from './helpers'

// Generated words must stay out of Playwright's recorded browser artifacts.
test.use({ trace: 'off', screenshot: 'off', video: 'off' })

test.describe('local device passphrase', () => {
  test('reopens the same vault with its generated PIN after locking and reloading', async ({
    page,
  }) => {
    test.setTimeout(180_000)
    await Effect.runPromise(
      Effect.tryPromise(async () => {
        await page.goto('/app/')
        const choice = page.getByTestId(
          'device-protection-device-passphrase-choice',
        )
        await expect(choice).toBeVisible({
          timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
        })
        const words = page.getByTestId(
          'device-protection-device-passphrase-words',
        )
        await expect(words).toHaveCount(0)
        await choice.click()
        const pin = await readDevicePassphrase(words)
        const written = page.getByTestId(
          'device-protection-device-passphrase-continue',
        )
        await written.click()
        await expect(words).toHaveCount(0)
        const input = page.getByTestId(
          'device-protection-device-passphrase-input',
        )
        // A mistyped entry stays on this step with an inline error and keeps
        // the setup, so the same words can be shown again.
        await pin.mistype(input)
        await page
          .getByTestId('device-protection-device-passphrase-confirm')
          .click()
        await expect(
          page.getByTestId('device-protection-device-passphrase-mismatch'),
        ).toBeVisible()
        await expect(input).toBeFocused()
        await expect(input).toHaveValue('')
        const showAgain = page.getByTestId(
          'device-protection-device-passphrase-show-again',
        )
        await expect(showAgain).toHaveCSS('border-top-style', 'dotted')
        await expect(showAgain.locator('svg')).toBeVisible()
        await showAgain.click()
        expect(await pin.shownAgain(words)).toBe(true)
        await written.click()
        await expect(
          page.getByTestId('device-protection-device-passphrase-mismatch'),
        ).toHaveCount(0)
        await pin.confirm(input)
        const wait = { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS }
        await measureDevicePassphrase(
          page,
          DevicePassphraseAction.WebSetup,
          async () => {
            await page
              .getByTestId('device-protection-device-passphrase-confirm')
              .click()
            await expect(page.getByTestId('first-vault-start')).toBeHidden(wait)
          },
        )
        await expectFirstVaultOpen(page)
        const originalStoreId = await openStoreId(page)
        await page.getByTestId('header-lock-vault-btn').click()
        await expect(page.getByTestId('keyring-vault-row').first()).toBeVisible(
          wait,
        )
        await page.reload()
        await openVaultPanelAndUnlock(page, originalStoreId)
        const unlock = page.getByTestId(
          'device-protection-device-passphrase-unlock',
        )
        await expect(input).toBeVisible(wait)
        await expect(
          page.locator('dialog[data-testid="passkey-auth-overlay"]:modal'),
        ).toBeVisible()
        await pin.mistype(input)
        await unlock.click()
        await expect(page.getByTestId('device-protection-error')).toBeVisible(
          wait,
        )
        await expect(openVaultRow(page)).toHaveCount(0)
        await pin.confirm(input)
        await measureDevicePassphrase(
          page,
          DevicePassphraseAction.WebUnlock,
          async () => {
            await unlock.click()
            await expect(input).toBeHidden(wait)
          },
        )
        await openVaultPage(page)
        expect(await openStoreId(page)).toBe(originalStoreId)
      }),
    )
  })
})
