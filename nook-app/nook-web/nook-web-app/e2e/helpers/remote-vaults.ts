import { expect, type Page } from '@playwright/test'
import {
  addSecret,
  connectGoogleDriveGenesisDevice,
  disableVaultIdleLock,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  listLocalVaultEntries,
  openKeyringsPage,
  openStoreId,
  switchToVaultFromKeyrings,
  syncKeyringNow,
} from '../helpers'
import {
  type LocalFileSyncE2eTarget,
  waitForSyncRemoteState,
} from '../sync-provider'

export async function localStoreIds(page: Page) {
  return (await listLocalVaultEntries(page)).map((entry) => entry.store_id)
}

export async function keepRemoteSecret(page: Page, label: string) {
  await disableVaultIdleLock(page)
  await expect(page.getByTestId('vault-panel')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await addSecret(page, label, 'Remote fixture secret ' + label)
  return openStoreId(page)
}

/** Both stores are created and filed under one keyring through the ordinary UI. */
export async function keepTwoVaults(
  page: Page,
  target: LocalFileSyncE2eTarget,
) {
  await connectGoogleDriveGenesisDevice(
    page,
    target.pat,
    target.repoName,
    target.stub,
  )
  const first = await keepRemoteSecret(page, 'North')
  await waitForSyncRemoteState(target, (state) => state.secretIds.length >= 1)
  await openKeyringsPage(page)
  await page.getByTestId('keyring-new-vault').click()
  const secondName = 'Reference library'
  await page.getByTestId('login-vault-name-input').fill(secondName)
  await page.getByTestId('login-create-additional-vault-btn').click()
  await expect
    .poll(
      async () => {
        const open = await openStoreId(page)
        const entries = await listLocalVaultEntries(page)
        return entries.find((entry) => entry.store_id === open)?.label
      },
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    .toBe(secondName)
  const second = await openStoreId(page)
  expect(second).not.toBe(first)
  await expect(page.getByTestId('login-new-vault-panel')).toBeHidden({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await switchToVaultFromKeyrings(page, second)
  await expect(
    page.getByRole('heading', { name: secondName, exact: true }),
  ).toBeVisible()
  expect(await keepRemoteSecret(page, 'East')).toBe(second)
  await syncKeyringNow(page)
  await waitForSyncRemoteState(target, (state) => state.secretIds.length >= 2)
  return { first, second }
}
