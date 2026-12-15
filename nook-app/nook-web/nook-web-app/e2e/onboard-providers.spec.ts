import { expect, test } from './fixtures'
import {
  clearBrowserVault,
  connectLocalVault,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  forceVaultQuiescentForE2e,
  openKeyringPanel,
  openOnboardDevicePanel,
  pickOnboardInviteAccount,
  seedExtraOauthFileProviders,
  seedOauthFileSyncProvidersWhileUnlocked,
  installOauthFileRemoteForLocalE2e,
  UI_TIMEOUT_MS,
  unlockVaultOnLogin,
  waitForLoadedSyncProviders,
  readLocalVaultYamlFromIdb,
  e2eAccount,
} from './helpers'

test.describe('keyring onboarding provider picker', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/app/')
    await clearBrowserVault(page)
    await page.reload()
    await connectLocalVault(page)
  })

  test('asks for a sync provider before a keyring code can be created', async ({
    page,
  }) => {
    // The keyring panel leads with a sync provider and holds adding a device
    // until one exists.
    await openKeyringPanel(page)
    await expect(page.getByTestId('keyring-action-add-sync')).toHaveAttribute(
      'data-lead',
      'true',
    )
    const addDevice = page.getByTestId('keyring-action-add-device')
    await expect(addDevice).toBeDisabled()
    await expect(page.getByTestId('keyring-panel-devices')).toContainText(
      'Connect your cloud first',
    )

    // The flow itself, reached by its route, starts at the same step.
    await openOnboardDevicePanel(page)

    await expect(page.getByTestId('onboard-no-keyring-mount')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })
    await expect(page.getByTestId('onboard-device-submit')).toHaveCount(0)
    await expect(page.getByTestId('onboard-provider-list')).toHaveCount(0)

    await page.getByTestId('onboard-open-sync-btn').click()
    await expect(page.getByTestId('storage-providers-section')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })
  })

  test('the device invitation remembers its overview across browser navigation', async ({
    page,
  }) => {
    await seedOauthFileSyncProvidersWhileUnlocked(page)
    await openOnboardDevicePanel(page)
    await expect(page).toHaveURL(/\/identity\/devices\/add\?from=overview$/)
    await page.goBack()
    await expect(page.getByTestId('keyring-overview')).toBeVisible()
    await page.goForward()
    await page.getByTestId('add-device-back').click()
    await expect(page).toHaveURL(/\/identity$/)
    await expect(page.getByTestId('keyring-overview')).toBeVisible()
  })

  test('creates codes through a keyring mount with a generated passphrase', async ({
    page,
  }) => {
    await seedOauthFileSyncProvidersWhileUnlocked(page)
    await openOnboardDevicePanel(page)
    await page.getByTestId('drive-other-ways').click()
    await expect(page.getByTestId('invite-row-recipient')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await pickOnboardInviteAccount(page)
    await expect(page.getByTestId('onboard-device-submit')).toBeEnabled({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })

    const passphrase = page.getByTestId('onboard-passphrase-input')
    const customize = page.getByTestId('onboard-customize-passphrase')
    await expect(customize).toHaveAttribute('aria-expanded', 'false')
    await expect(passphrase).toHaveCount(0)
    await customize.click()
    await expect(customize).toHaveAttribute('aria-expanded', 'true')
    const generated = await passphrase.inputValue()
    const fourWords = /^[a-z]+(?:-[a-z]+){3}$/
    expect(fourWords.test(generated)).toBe(true)
    await page.getByTestId('onboard-new-passphrase-btn').click()
    const rerolled = await passphrase.inputValue()
    expect(fourWords.test(rerolled) && rerolled !== generated).toBe(true)
    await customize.click()
    await expect(passphrase).toHaveCount(0)
    await page.getByTestId('onboard-device-submit').click()
    const issued = page.getByTestId('onboard-passphrase-display')
    await expect(issued).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    expect((await issued.innerText()) === rerolled).toBe(true)
  })

  test('shows file and account hints for multiple oauth-file keyring mounts', async ({
    page,
  }) => {
    const personalToken = 'ya29.e2e-personal-access-token-secret'
    const workToken = 'ya29.e2e-work-access-token-secret'

    const providers = [
      {
        id: 'file-personal',
        label: 'File · personal',
        fileName: 'personal.yaml',
        accessToken: personalToken,
        account: e2eAccount('personal@example.com'),
      },
      {
        id: 'file-work',
        label: 'File · work',
        fileName: 'work.yaml',
        accessToken: workToken,
        account: e2eAccount('work@example.com'),
      },
    ]

    await seedExtraOauthFileProviders(page, providers)
    const vaultYaml = await readLocalVaultYamlFromIdb(page)
    for (const provider of providers) {
      await installOauthFileRemoteForLocalE2e(page, {
        fileName: provider.fileName,
        vaultYaml,
      })
    }

    await page.reload()
    await expect(page.getByTestId('keyring-vault-row').first()).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })
    await unlockVaultOnLogin(page)
    await expect(page.getByTestId('vault-panel')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })
    await forceVaultQuiescentForE2e(page)
    await waitForLoadedSyncProviders(page, 2)

    await openOnboardDevicePanel(page)
    await page.getByTestId('drive-other-ways').click()
    const settings = page.getByTestId('invite-provider-settings')
    await expect(settings).toBeEnabled({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await settings.click()
    const providerList = page.getByTestId('onboard-provider-list')
    await expect(providerList).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })

    const personal = page.getByTestId('onboard-provider-file-personal')
    const work = page.getByTestId('onboard-provider-file-work')
    await expect(personal).toBeVisible()
    await expect(work).toBeVisible()

    // A Google Drive row names its account; Drive keeps one Nook folder each.
    await expect(
      page.getByTestId('onboard-provider-detail-file-personal'),
    ).toContainText('personal@example.com')
    await expect(
      page.getByTestId('onboard-provider-detail-file-work'),
    ).toContainText('work@example.com')
    await expect(providerList).toContainText('personal@example.com')
    await expect(providerList).toContainText('work@example.com')
    await expect(providerList).not.toContainText(personalToken)
    await expect(providerList).not.toContainText(workToken)
    await expect(page.getByTestId('onboard-provider-local')).toHaveCount(0)

    // Every provider is in the invite until it is left out.
    await expect(work).toBeChecked()
    await expect(personal).toBeChecked()
    // Loading the sharing lists can briefly disable the entire provider group.
    await expect(personal).toBeEnabled({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await personal.click()
    await expect(personal).not.toBeChecked()
    await expect(work).toBeChecked()
    await personal.press('Escape')
    await expect(providerList).toBeHidden()
    await expect(settings).toBeFocused()
    await settings.press('Enter')
    await expect(providerList).toBeVisible()
    await expect(personal).not.toBeChecked()
    await personal.press('Space')
    await expect(personal).toBeChecked()
    await expect(work).toBeChecked()
  })
})
