import { test, expect, type Page } from './fixtures'
import {
  createFirstRunKey,
  createFirstCloudVault,
  createIsolatedContext,
  openReturningVaultRoutes,
  expectStorageChoice,
  listLocalVaultEntries,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  syncMockPasskey,
} from './helpers'
import { createLocalE2eGoogleDriveVaultStub } from './drive-stub'
import { watchDriveWrites } from './incremental-sync-requests'
import { en as enLocale } from '../tests/fixtures/locales'

test.use({ trace: 'off', screenshot: 'off', video: 'off' })
const wait = { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS }

async function discover(page: Page) {
  await page.getByTestId('setup-start-cloud').click()
  await page.getByTestId('provider-option-oauth-file').click()
}

async function useSavedPasskey(owner: Page, reader: Page) {
  await syncMockPasskey(owner, reader)
  await openReturningVaultRoutes(reader)
  await reader.getByTestId('device-protection-use-existing-choice').click()
  await expectStorageChoice(reader)
  await discover(reader)
}

test('a fresh browser with the same passkey explains locked High keyrings without requesting access', async ({
  page: owner,
  browser,
}) => {
  const drive = createLocalE2eGoogleDriveVaultStub()
  const options = { accessToken: 'ya29.e2e-cloud-inventory' }
  const second = await createIsolatedContext(browser)
  const fresh = await createIsolatedContext(browser)
  try {
    const other = await second.newPage()
    const reader = await fresh.newPage()
    for (const page of [owner, other, reader])
      await drive.install(page, options)
    await owner.goto('/app/')
    await createFirstRunKey(owner)
    await discover(owner)
    await createFirstCloudVault(owner, 'Original')
    await expect(owner.getByTestId('drive-invite-options')).toBeVisible(wait)
    await useSavedPasskey(owner, other)
    const first = other.getByTestId('setup-keyring')
    await expect(first).toHaveAttribute('data-setup', 'requestToJoin', wait)
    await createFirstCloudVault(other, 'Second')
    await expect(other.getByTestId('drive-invite-options')).toBeVisible(wait)
    // The fixture retains the selected passkey handle in the tab, separately
    // from the local Nook identity. Never report either handle on failure.
    const handle = await owner.evaluate(() => window.name)
    const samePasskey = async (page: Page) =>
      handle.startsWith('nook-e2e-passkey:[') &&
      (await page.evaluate(() => window.name)) === handle
    expect(await samePasskey(other)).toBe(true)
    const writes = watchDriveWrites(reader)
    await reader.setViewportSize({ width: 390, height: 844 })
    await useSavedPasskey(owner, reader)
    const rows = reader.getByTestId('setup-keyring')
    await expect(rows).toHaveCount(2, wait)
    expect(await samePasskey(reader)).toBe(true)
    const requests = rows.getByTestId('setup-keyring-join')
    await expect(requests).toHaveCount(2)
    await expect(rows.getByTestId('setup-keyring-continue')).toHaveCount(0)
    await expect(
      reader.getByTestId('guided-inventory-access-notice'),
    ).toHaveText(enLocale.cloud_inventory.device_access_notice)
    for (const request of await requests.all()) {
      await expect(request).toBeEnabled()
      await expect(request).toHaveAccessibleDescription(
        enLocale.cloud_inventory.device_access_notice,
      )
    }
    expect(await listLocalVaultEntries(reader)).toHaveLength(0)
    expect(writes).toEqual([])
    await reader.getByTestId('keyring-page-back').click()
    await expect(reader.getByTestId('provider-option-oauth-file')).toBeVisible()
    expect(writes).toEqual([])
  } finally {
    await Promise.all([second.close(), fresh.close()])
  }
})
