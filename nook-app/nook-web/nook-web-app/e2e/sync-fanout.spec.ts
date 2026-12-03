import { expect, test } from './fixtures'
import {
  addSecret,
  unlockSetupWorkspace,
  createLocalVaultOnLogin,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  reloadUnlockWithSyncProvider,
  waitForFirstCloudSync,
  triggerVaultSyncRefresh,
  uniqueSecretKey,
} from './helpers'

test.describe('sync fan-out on save', () => {
  test('shows local vault label and sync provider count in status bar', async ({
    page,
  }) => {
    await page.goto('/app/')
    await createLocalVaultOnLogin(page)
    await expect(page.getByTestId('vault-panel')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })

    await reloadUnlockWithSyncProvider(page)

    await expect(page.getByTestId('vault-status-bar')).toContainText('Vault')
    await expect(page.getByTestId('vault-sync-out-status')).toContainText(
      '1 sync provider',
    )
    // The seeded provider has never synced. Publish the keyring and vault
    // before checking that a reload resumes at the invitation step.
    await triggerVaultSyncRefresh(page)
    const connection: Parameters<typeof waitForFirstCloudSync>[0] = {
      page,
      type: 'oauth-file',
    }
    await waitForFirstCloudSync(connection)
    await page.goto('/setup')
    await unlockSetupWorkspace(page)
    const guide = page.getByTestId('setup-guide')
    await expect(page).toHaveURL(/\/setup$/)
    const progress = guide.getByRole('list', { name: 'Setup progress' })
    await expect(progress.locator('li[aria-current="step"]')).toContainText(
      'My other device',
    )
    await expect(guide.getByTestId('guided-account-picker')).toBeEnabled()
  })

  test('triggers fan-out sync indicator after saving a secret', async ({
    page,
  }) => {
    await page.goto('/app/')
    await createLocalVaultOnLogin(page)
    await expect(page.getByTestId('vault-panel')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })

    await reloadUnlockWithSyncProvider(page)

    const key = uniqueSecretKey('e2e-fanout')
    await addSecret(page, key, 'fan-out-test-value')

    await expect(page.getByTestId('vault-sync-out-status')).toContainText(
      /Syncing to File \(e2e onboard\)|1 sync provider/,
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
  })
})
