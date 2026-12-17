import { expect, type Page } from '@playwright/test'
import {
  addSecret,
  assertVaultReady,
  beginAddSyncProvider,
  clearBrowserVault,
  connectLocalVault,
  expandSettingsSection,
  openStorageSettings,
  openVaultPage,
  uniqueSecretKey,
  waitForVaultOperationsIdle,
} from './helpers'
import {
  localFolderSnapshot,
  waitForLocalFolderEventRecords,
  type LocalFolderRecord,
} from './local-folder-mock'

/** One vault a local folder holds, and the keyring folder that files it. */
export type FiledVault = {
  readonly keyringId: string
  readonly storeId: string
}

const FILED_VAULT_EVENT_PATH =
  /^meta-secret-nook\/(idn_[^/]+)\/(store_[^/]+)\/events\//

/** The vaults a folder snapshot holds, each with the keyring filing it. */
export function filedVaults(records: LocalFolderRecord[]): FiledVault[] {
  const vaults = new Map<string, FiledVault>()
  for (const record of records) {
    const match = FILED_VAULT_EVENT_PATH.exec(record.path)
    const [, keyringId = '', storeId = ''] = match ? match : []
    if (keyringId && storeId)
      vaults.set(`${keyringId}/${storeId}`, { keyringId, storeId })
  }
  return [...vaults.values()]
}

const FILED_KEYRING_LOG_PATH = /^meta-secret-nook\/(idn_[^/]+)\/log\/events\//

/** The keyrings filing a vault in the folder without their control log
 * there, followed by the folder's layout so a miss shows where things went. */
function unloggedFilingKeyrings(records: LocalFolderRecord[]): string[] {
  const logged = new Set(
    records.flatMap((record) => {
      const match = FILED_KEYRING_LOG_PATH.exec(record.path)
      return match && match[1] ? [match[1]] : []
    }),
  )
  const missing = filedVaults(records)
    .filter((vault) => !logged.has(vault.keyringId))
    .map((vault) => `no log: ${vault.keyringId}`)
  if (missing.length === 0) return []
  const layout = new Set(
    records.map((record) => record.path.split('/').slice(0, 4).join('/')),
  )
  return [...missing, ...layout]
}

/** The keyring log reaches the folder after the vault's events. Wiping the
 * browser before it lands would leave the keyring unrecoverable there. */
export async function waitForFilingKeyringLogs(page: Page): Promise<void> {
  await expect
    .poll(async () => unloggedFilingKeyrings(await localFolderSnapshot(page)), {
      timeout: 30_000,
    })
    .toEqual([])
}

/** The store ids of the vaults a folder snapshot holds. */
export function vaultFolders(records: LocalFolderRecord[]): string[] {
  return [...new Set(filedVaults(records).map((vault) => vault.storeId))]
}

export async function connectLocalFolderProviderFromSettings(page: Page) {
  await openStorageSettings(page)
  await expandSettingsSection(page, 'storage')
  await beginAddSyncProvider(page)
  await page.getByTestId('provider-option-local-folder').click()
  await expect(page.getByTestId('local-folder-setup')).toBeVisible()
  await page.getByTestId('settings-choose-local-folder-btn').click()
  await expect(page.getByTestId('settings-local-folder-selected')).toHaveText(
    'Nook Backup',
  )
  await page.getByTestId('settings-connect-local-folder-btn').click()
  await waitForVaultOperationsIdle(page)
}

/** Two vaults back up into the same folder; neither touches the other's
 * events. Each comes from a fresh browser, so each is filed under the
 * keyring that browser created. */
export async function backUpTwoVaultsToOneFolder(
  page: Page,
  createSecondVault = connectLocalVault,
): Promise<{ sharedFolder: LocalFolderRecord[]; latestStoreId: string }> {
  await connectLocalVault(page)
  await connectLocalFolderProviderFromSettings(page)
  await openVaultPage(page)
  await assertVaultReady(page)
  await addSecret(
    page,
    uniqueSecretKey('folder-shared-first'),
    'folder-shared-first-value',
  )
  const firstVault = await waitForLocalFolderEventRecords(page)
  await waitForFilingKeyringLogs(page)

  await clearBrowserVault(page)
  await createSecondVault(page)
  await connectLocalFolderProviderFromSettings(page)
  await openVaultPage(page)
  await assertVaultReady(page)
  await addSecret(
    page,
    uniqueSecretKey('folder-shared-second'),
    'folder-shared-second-value',
  )
  await expect
    .poll(async () => vaultFolders(await localFolderSnapshot(page)).length, {
      timeout: 30_000,
    })
    .toBe(2)
  await waitForFilingKeyringLogs(page)
  const sharedFolder = await localFolderSnapshot(page)
  for (const record of firstVault) expect(sharedFolder).toContainEqual(record)
  const [firstStoreId] = vaultFolders(firstVault)
  const [latestStoreId = ''] = vaultFolders(sharedFolder).filter(
    (storeId) => storeId !== firstStoreId,
  )
  return { sharedFolder, latestStoreId }
}
