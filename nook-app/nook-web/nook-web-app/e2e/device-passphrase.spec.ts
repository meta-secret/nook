import { protectPassphraseArtifacts } from './helpers/passphrase-artifacts'
import { Effect } from 'effect'
import { checkDiagramTitle } from './helpers/setup-diagram'
import {
  measureDevicePassphrase,
  readDevicePassphrase,
  DevicePassphraseAction,
} from './helpers/device-passphrase'
import { expect, test, type Page } from './fixtures'
import {
  createFirstRunKey,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  expectFirstVaultOpen,
  openStoreId,
  openVaultPage,
  openVaultPanelAndUnlock,
  openVaultRow,
} from './helpers'

// Generated words must stay out of Playwright's recorded browser artifacts.
protectPassphraseArtifacts(test)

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
        await expect.poll(() => words.count()).toBe(0)
        await choice.click()
        const diagram = page.getByTestId('welcome-diagram')
        await checkDiagramTitle(diagram)
        const pin = await readDevicePassphrase(words)
        const written = page.getByTestId(
          'device-protection-device-passphrase-continue',
        )
        await written.click()
        await checkDiagramTitle(diagram)
        await expect.poll(() => words.count()).toBe(0)
        const input = page.getByTestId(
          'device-protection-device-passphrase-input',
        )
        // A mistyped entry stays on this step with an inline error and keeps
        // the setup, so the same words can be shown again.
        await pin.mistype(input)
        await page
          .getByTestId('device-protection-device-passphrase-confirm')
          .click()
        const mismatch = page.getByTestId(
          'device-protection-device-passphrase-mismatch',
        )
        await expect.poll(() => mismatch.isVisible()).toBe(true)
        await expect
          .poll(() => input.evaluate((node) => document.activeElement === node))
          .toBe(true)
        await expect
          .poll(async () => (await input.inputValue()) === '')
          .toBe(true)
        const showAgain = page.getByTestId(
          'device-protection-device-passphrase-show-again',
        )
        await expect(showAgain).toHaveCSS('border-top-style', 'dotted')
        await expect(showAgain.locator('svg')).toBeVisible()
        await showAgain.click()
        expect(await pin.shownAgain(words)).toBe(true)
        await written.click()
        await expect.poll(() => words.count()).toBe(0)
        await expect.poll(() => mismatch.count()).toBe(0)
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
        await pin.confirmSpaced(input)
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
  await setupPhonePassphrase(page)
  const wait = { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS }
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

async function setupPhonePassphrase(page: Page) {
  await page.goto('/app/')
  const wait = { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS }
  await page
    .getByTestId('device-protection-device-passphrase-choice')
    .click(wait)
  const words = page.getByTestId('device-protection-device-passphrase-words')
  const passphrase = await readDevicePassphrase(words)
  await page.getByTestId('device-protection-device-passphrase-continue').click()
  await expect.poll(() => words.count()).toBe(0)
  await passphrase.confirm(
    page.getByTestId('device-protection-device-passphrase-input'),
  )
  await page.getByTestId('device-protection-device-passphrase-confirm').click()
  await page.getByTestId('setup-open-vault').click(wait)
  return passphrase
}

async function startReturningUnlock(page: Page) {
  const wait = { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS }
  await expect(page.getByTestId('add-secret-btn')).toBeVisible(wait)
  const store = await openStoreId(page)
  await page.getByTestId('mobile-lock-btn').click()
  const unlock = page.getByTestId('mobile-returning-unlock')
  const expectLocked = async () => {
    await expect(page.getByTestId('mobile-returning-vault')).toBeVisible(wait)
    await expect(page).toHaveURL(/\/vault$/)
    await expect(unlock).toBeInViewport()
    await expect(page.getByTestId('keyring-card')).toBeHidden()
    await expect(page.getByTestId('vault-panel')).toBeHidden()
    await expect(page.getByTestId('mobile-tab-bar')).toBeHidden()
  }
  await expectLocked()
  await page.reload()
  await expectLocked()
  await unlock.click()
  return store
}

async function expectReturningSecrets(page: Page, store: string) {
  await expect(page.getByTestId('mobile-tab-secrets')).toHaveAttribute(
    'aria-current',
    'page',
    { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
  )
  await expect(page.getByTestId('mobile-returning-vault')).toBeHidden()
  await expect(page.getByTestId('keyring-card')).toBeHidden()
  await expect(page.getByTestId('vault-panel')).toBeVisible()
  await expect(page.getByTestId('add-secret-btn')).toBeVisible()
  const tabs = page.getByTestId('mobile-tab-bar')
  await expect(tabs.getByRole('button')).toHaveCount(4)
  for (const tab of ['secrets', 'sync', 'keys', 'more']) {
    await expect(tabs.getByTestId(`mobile-tab-${tab}`)).toBeInViewport()
  }
  expect(await openStoreId(page)).toBe(store)
}

test('returning phone opens Secrets directly after one passkey unlock', async ({
  page,
}) => {
  await page.setViewportSize({ width: 440, height: 956 })
  await page.goto('/app/')
  await createFirstRunKey(page)
  await page.getByTestId('setup-open-vault').click()
  const store = await startReturningUnlock(page)
  await expectReturningSecrets(page, store)
})

test('returning phone opens Secrets after confirming its device passphrase', async ({
  page,
}) => {
  await page.setViewportSize({ width: 440, height: 956 })
  const passphrase = await setupPhonePassphrase(page)
  const store = await startReturningUnlock(page)
  await passphrase.confirm(
    page.getByTestId('device-protection-device-passphrase-input'),
  )
  await page.getByTestId('device-protection-device-passphrase-unlock').click()
  await expectReturningSecrets(page, store)
})
