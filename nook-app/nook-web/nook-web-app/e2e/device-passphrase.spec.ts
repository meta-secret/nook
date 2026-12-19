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

test('local passphrase setup opens Secrets directly and keeps phone tasks separate', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await page.goto('/app/')
  const wait = { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS }
  await page
    .getByTestId('device-protection-device-passphrase-choice')
    .click(wait)
  const words = page.getByTestId('device-protection-device-passphrase-words')
  const passphrase = await readDevicePassphrase(words)
  await page.getByTestId('device-protection-device-passphrase-continue').click()
  await expect(words).toHaveCount(0)
  await passphrase.confirm(
    page.getByTestId('device-protection-device-passphrase-input'),
  )
  await page.getByTestId('device-protection-device-passphrase-confirm').click()
  await page.getByTestId('setup-open-vault').click(wait)
  const secrets = page.getByTestId('mobile-tab-secrets')
  await expect(secrets).toHaveAttribute('aria-current', 'page', wait)
  await expect(page.getByTestId('keyring-card')).toBeHidden()
  await expect(page.getByTestId('add-secret-btn')).toBeVisible()
  await page.getByTestId('mobile-local-banner').click()
  await expect(page.getByTestId('mobile-sync')).toBeVisible()
  await expect(page.getByTestId('mobile-tab-sync')).toHaveAttribute(
    'aria-current',
    'page',
  )
  await expect(page.getByTestId('add-secret-btn')).toBeHidden()
  await page.getByTestId('mobile-tab-keys').click()
  await expect(page.getByTestId('mobile-check-access')).toBeVisible()
  await expect(page.getByTestId('mobile-keys-add-device')).toBeVisible()
  await expect(page.getByTestId('mobile-sync')).toBeHidden()
  await page.getByTestId('mobile-tab-more').click()
  await page.getByTestId('delete-local-vault-button').click()
  const cancel = page.getByTestId('delete-local-vault-cancel')
  await expect(cancel).toBeFocused()
  await cancel.click()
  await expect(page.getByTestId('delete-local-vault-confirm')).toBeHidden()
  await secrets.click()
  await expect(page.getByTestId('mobile-local-banner')).toBeVisible()
})
