import type { Page } from '@playwright/test'
import { expect, test } from './fixtures'
import {
  connectLocalVault,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  installPasskeyMock,
  ManagePage,
  openKeyringsPage,
  openManagePage,
  readLocalVaultYamlFromIdb,
  UI_TIMEOUT_MS,
  storeIdOfVaultYaml,
} from './helpers'

function vaultAdminEntry(page: Page, storeId: string) {
  return page.locator(
    `[data-testid="vault-admin-entry"][data-store-id="${storeId}"]`,
  )
}

test('Manage → Vaults lists only the vaults the keyring in use owns', async ({
  page,
}) => {
  await page.addInitScript(() => {
    localStorage.setItem('nook_e2e_manual_passkey', 'true')
  })
  await installPasskeyMock(page)
  await connectLocalVault(page)
  const firstStoreId = storeIdOfVaultYaml(await readLocalVaultYamlFromIdb(page))

  // The first keyring's Vaults page lists its own vault.
  await openManagePage(page, ManagePage.Vaults)
  await expect(vaultAdminEntry(page, firstStoreId)).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })

  // A second passkey protects the Travel keyring and its own vault.
  await openKeyringsPage(page)
  await page.getByTestId('keyring-switcher').click()
  await page.getByTestId('keyring-new').click()
  await page.getByTestId('new-keyring-name-input').fill('Travel')
  await page.getByTestId('new-keyring-continue').click()
  await expect(page.getByTestId('new-keyring-key')).toBeVisible({
    timeout: UI_TIMEOUT_MS,
  })
  await page.getByTestId('device-protection-setup-btn').click()
  await expect(page.getByTestId('new-keyring-ready')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await page.getByTestId('new-keyring-vault-input').fill('Trip')
  await page.getByTestId('new-keyring-create-vault').click()
  await expect
    .poll(
      async () => storeIdOfVaultYaml(await readLocalVaultYamlFromIdb(page)),
      {
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      },
    )
    .not.toBe(firstStoreId)
  const tripStoreId = storeIdOfVaultYaml(await readLocalVaultYamlFromIdb(page))
  await openKeyringsPage(page)
  await expect(page.getByTestId('keyring-switcher')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await expect(page.getByTestId('keyring-card')).toHaveCount(1)
  await expect(page.getByTestId('keyring-card-label')).toHaveText('Travel')

  // Travel's Vaults page lists Trip only: the first keyring's vault is
  // stored on this browser too, but it is not Travel's to rename or delete
  // everywhere.
  await openManagePage(page, ManagePage.Vaults)
  await expect(vaultAdminEntry(page, tripStoreId)).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await expect(
    page.locator(
      `[data-testid="vault-admin-name"][data-store-id="${tripStoreId}"]`,
    ),
  ).toContainText('Trip')
  await expect(vaultAdminEntry(page, firstStoreId)).toHaveCount(0)
  await expect(page.getByTestId('vault-admin-entry')).toHaveCount(1)

  // The open vault renames from its row; the name is recorded in the vault's
  // event log, so every device of the keyring shows it.
  const tripRename = page.locator(
    `[data-testid="vault-admin-rename-btn"][data-store-id="${tripStoreId}"]`,
  )
  await tripRename.click()
  await page
    .locator(
      `[data-testid="vault-admin-name-input"][data-store-id="${tripStoreId}"]`,
    )
    .fill('Trip 2026')
  await tripRename.click()
  await expect(
    page.locator(
      `[data-testid="vault-admin-name"][data-store-id="${tripStoreId}"]`,
    ),
  ).toContainText('Trip 2026', { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
})
