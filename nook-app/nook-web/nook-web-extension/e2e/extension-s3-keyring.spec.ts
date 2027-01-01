import { expect, test } from '@playwright/test'
import enLocale from '../../nook-web-shared/src/vault-app/lib/extension/locales/en.json' with { type: 'json' }
import { LocalS3Identity } from '../scripts/local-s3'
import {
  PairedVaultsMessageType,
  type KeyringVaultsRefreshMessage,
} from '../src/lib/paired-vaults'
import { approveExtensionConnect } from './helpers/extension-approval'
import {
  attachNookLogsForTest,
  EXTENSION_UNLOCK_TIMEOUT_MS,
  installMockPasskeyRuntime,
  isHostedSmoke,
  launchExtensionContext,
  PAIRING_GRANT_PREFIX,
  readExtensionStorage,
  reuseNookTabForConnect,
  setupPasskeyExtensionPopup,
  showKeyringConsent,
  SimpleVaultFirstRun,
} from './helpers/extension-smoke-runtime'
import {
  addSecret,
  connectS3InFirstRun,
  createFirstRunKey,
  createIsolatedContext,
  disableVaultIdleLock,
  issueKeyringEnrollmentCode,
  localizeAppLinkForE2e,
  openVaultAfterKeyringJoin,
  openVaultPage,
  openKeyringsPage,
  readLocalVaultYamlFromIdb,
  redeemKeyringEnrollmentCode,
  triggerVaultSyncRefresh,
  uniqueS3KeyPrefix,
  uniqueSecretKey,
  storeIdOfVaultYaml,
} from '../../nook-web-app/e2e/helpers'

const VAULT_NAME = 'S3 vault'

function itemCount(count: number): string {
  return enLocale.extension.companion.item_count.replace(
    '{count}',
    String(count),
  )
}

// The Simple Vault keeps a keyring, its vault and a secret on the local S3
// server, and approves the extension, which takes the keyring's S3 provider.
// Every save on a Nook page in the extension's browser also reaches the
// extension through its page bridge, so the second secret comes from another
// app of the keyring in a separate browser, after the extension's vault page
// has closed: it reaches the extension only when the extension's keyring
// refresh (what the popup asks for after an unlock) reads the vault through
// S3 from its offscreen document.
test('the extension joins a keyring on S3 and reads its vault through the local S3 server', async ({
  browser,
  browserName,
}, testInfo) => {
  test.skip(browserName !== 'chromium', 'Chrome extensions require Chromium')
  test.skip(isHostedSmoke, 'Hosted smoke has no local S3 server')
  testInfo.setTimeout(240_000)

  const context = await launchExtensionContext(
    testInfo.outputPath('chromium-profile-s3-keyring'),
  )
  await context.addInitScript(installMockPasskeyRuntime)

  try {
    const setupPopup = await setupPasskeyExtensionPopup(context)
    const popupUrl = `chrome-extension://${new URL(setupPopup.url()).host}/popup/index.html`
    await setupPopup.close()

    const vaultPage = await context.newPage()
    try {
      await new SimpleVaultFirstRun(vaultPage).open()
      await createFirstRunKey(vaultPage)
    } finally {
      await attachNookLogsForTest(vaultPage, testInfo)
    }
    await expect(vaultPage.getByTestId('first-run-vault-step')).toHaveCount(0)
    await connectS3InFirstRun(
      vaultPage,
      {
        keyPrefix: uniqueS3KeyPrefix('extension'),
        identity: LocalS3Identity.DeviceA,
      },
      VAULT_NAME,
    )
    await openKeyringsPage(vaultPage)
    await expect(vaultPage.getByTestId('keyring-card-label')).toHaveText(
      'Personal',
      { timeout: EXTENSION_UNLOCK_TIMEOUT_MS },
    )
    const switcher = vaultPage.getByTestId('keyring-switcher')
    await expect(switcher).toHaveAttribute('aria-expanded', 'false')
    await switcher.click()
    await expect(vaultPage.getByTestId('keyring-new')).toBeVisible()
    await expect(vaultPage.getByTestId('keyring-recover')).toBeVisible()
    await expect(vaultPage.getByTestId('keyring-switch-option')).toHaveCount(0)
    await switcher.click()
    await disableVaultIdleLock(vaultPage)
    await openVaultPage(vaultPage)
    await addSecret(
      vaultPage,
      uniqueSecretKey('s3-extension'),
      's3-extension-secret-value',
    )
    await triggerVaultSyncRefresh(vaultPage)
    const storeId = storeIdOfVaultYaml(
      await readLocalVaultYamlFromIdb(vaultPage),
    )
    // While the vault is open, its member invites another app: the code
    // carries the open vault's key.
    const issued = await issueKeyringEnrollmentCode(vaultPage)
    const inviteLink = localizeAppLinkForE2e(vaultPage, issued.link)

    // Connect from the extension: the vault tab already open takes the
    // connect route, and its member approves the extension.
    const pairPopup = await context.newPage()
    await pairPopup.goto(`${popupUrl}?intent=pair`)
    const connectButton = pairPopup.getByTestId('connect-simple-vault-btn')
    await expect(connectButton).toBeVisible({
      timeout: EXTENSION_UNLOCK_TIMEOUT_MS,
    })
    const connectPage = await reuseNookTabForConnect({
      context,
      nookPage: vaultPage,
      connect: () => connectButton.click(),
    })
    await showKeyringConsent(connectPage)
    await approveExtensionConnect(connectPage)
    // The approved keyring's vault is paired, and the join did not fail.
    await expect
      .poll(
        async () =>
          (await readExtensionStorage(context))[
            `${PAIRING_GRANT_PREFIX}${storeId}`
          ],
        { timeout: EXTENSION_UNLOCK_TIMEOUT_MS },
      )
      .toBeTruthy()
    await expect(
      connectPage.locator('[data-extension-pairing-rejection-reason]'),
    ).toHaveCount(0)

    // The extension took the keyring's one sync provider: the S3 location.
    const grant = (await readExtensionStorage(context))[
      `${PAIRING_GRANT_PREFIX}${storeId}`
    ]
    expect(grant).toMatchObject({
      vaultName: VAULT_NAME,
      syncProviderCount: 1,
    })
    if (
      !grant ||
      typeof grant !== 'object' ||
      !('deviceId' in grant) ||
      typeof grant.deviceId !== 'string'
    ) {
      throw new Error('The S3 vault grant names no extension app')
    }

    // The extension's browser now keeps no Nook page open: nothing more
    // reaches the extension through it.
    await connectPage.close()

    // The other app joins in a separate browser and saves a second secret,
    // which it syncs to S3.
    const otherContext = await createIsolatedContext(browser)
    try {
      const otherApp = await otherContext.newPage()
      await otherApp.goto(inviteLink)
      await expect(otherApp.getByTestId('join-this-device')).toBeVisible({
        timeout: EXTENSION_UNLOCK_TIMEOUT_MS,
      })
      await redeemKeyringEnrollmentCode(otherApp, issued.passphrase)
      await openVaultAfterKeyringJoin(otherApp)
      await addSecret(
        otherApp,
        uniqueSecretKey('s3-extension-second'),
        's3-extension-second-secret-value',
      )
      await triggerVaultSyncRefresh(otherApp)
    } finally {
      await otherContext.close()
    }

    // Before its refresh the extension holds only the first secret.
    const popup = await context.newPage()
    await popup.goto(popupUrl)
    await expect(popup.getByTestId('extension-toolbar-menu')).toBeVisible({
      timeout: EXTENSION_UNLOCK_TIMEOUT_MS,
    })
    const vaultCount = popup
      .locator(
        `[data-testid="companion-vault"][data-vault-store-id="${storeId}"]`,
      )
      .getByTestId('companion-vault-count')
    await expect(vaultCount).toHaveText(itemCount(1), {
      timeout: EXTENSION_UNLOCK_TIMEOUT_MS,
    })

    // The refresh reads the keyring's log and the vault's events from the
    // local server, so the second secret arrives only through S3.
    const refresh: KeyringVaultsRefreshMessage = {
      type: PairedVaultsMessageType.RefreshKeyring,
      deviceId: grant.deviceId,
    }
    const refreshed = await popup.evaluate(
      (message) =>
        new Promise((resolve) => {
          chrome.runtime.sendMessage(message, resolve)
        }),
      refresh,
    )
    expect(refreshed).toEqual({ ok: true, paired: 0, awaitingGrant: 0 })

    await popup.reload()
    await expect(vaultCount).toHaveText(itemCount(2), {
      timeout: EXTENSION_UNLOCK_TIMEOUT_MS,
    })
  } finally {
    await context.close()
  }
})
