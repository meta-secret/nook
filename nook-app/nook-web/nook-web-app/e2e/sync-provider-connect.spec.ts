import { expect, test } from './fixtures'
import {
  createLocalVaultOnLogin,
  E2E_OAUTH_ONBOARD_PROVIDER,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  reloadUnlockWithSyncProvider,
  waitForFirstCloudSync,
  UI_TIMEOUT_MS,
  openManagePage,
  ManagePage,
} from './helpers'

test.describe('sync provider settings', () => {
  test('shows sync now for a saved local sync provider', async ({ page }) => {
    await page.goto('/app/')
    await createLocalVaultOnLogin(page)
    await expect(page.getByTestId('vault-panel')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })

    await reloadUnlockWithSyncProvider(page)

    await openManagePage(page, ManagePage.Sync)
    await expect(page.getByTestId('settings-provider-oauth-file')).toBeVisible()
    const syncNow = page.getByTestId(
      `sync-provider-${E2E_OAUTH_ONBOARD_PROVIDER.id}`,
    )
    await expect(syncNow).toBeVisible()
    const syncStatus = page.getByTestId(
      `sync-status-${E2E_OAUTH_ONBOARD_PROVIDER.id}`,
    )
    // The saved provider row can appear while verification is still running.
    await expect(syncNow).toBeEnabled({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    await syncNow.click()
    const connection: Parameters<typeof waitForFirstCloudSync>[0] = {
      page,
      type: 'oauth-file',
    }
    await waitForFirstCloudSync(connection)
    await expect(syncStatus).toHaveText(/^Last synced\s+.*\d/i)
  })
})
