import { chromium, expect, test } from '@playwright/test'
import { approveExtensionConnect } from './helpers/extension-approval'
import {
  attachNookLogsForTest,
  EXTENSION_UNLOCK_TIMEOUT_MS,
  extensionDir,
  getServiceWorker,
  installMockPasskeyRuntime,
  isHostedSmoke,
  PAIRING_GRANT_PREFIX,
  readExtensionStorage,
  setupPasskeyExtensionPopup,
  simpleVaultBaseUrl,
  reuseNookTabForConnect,
  showKeyringConsent,
} from './helpers/extension-smoke-runtime'
import {
  connectGithubSyncProviderFromSettings,
  createLocalE2eGithubVaultStub,
  createLocalVaultOnLogin,
  readLocalVaultYamlFromIdb,
  storeIdOfVaultYaml,
  waitForVaultAppMount,
  waitForVaultInitialized,
} from '../../nook-web-app/e2e/helpers'

const GITHUB_REPO = 'nook-extension-identity'
const GITHUB_PAT = 'ghp_test_token'
const chromiumExecutablePath = ((v) => (v ? v : ''))(
  process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH?.trim(),
)

// The vault page reaches GitHub through Playwright's stub. The extension's
// offscreen session is outside Playwright's routing, so GitHub resolves
// nowhere for it. The extension still joins the keyring: the web app adds it
// by its own key and hands it the keyring's log, so no provider is needed.
test('the extension joins the keyring from the approval without reaching its provider', async ({
  browserName,
}, testInfo) => {
  test.skip(browserName !== 'chromium', 'Chrome extensions require Chromium')
  test.skip(isHostedSmoke, 'Hosted smoke has no GitHub stub')
  testInfo.setTimeout(240_000)

  const context = await chromium.launchPersistentContext(
    testInfo.outputPath('chromium-profile-keyring-membership'),
    {
      channel: 'chromium',
      headless: true,
      ...(chromiumExecutablePath
        ? { executablePath: chromiumExecutablePath }
        : {}),
      args: [
        `--disable-extensions-except=${extensionDir}`,
        `--load-extension=${extensionDir}`,
        '--host-resolver-rules=MAP api.github.com ~NOTFOUND',
      ],
    },
  )
  await context.addInitScript(installMockPasskeyRuntime)

  try {
    const popupPage = await setupPasskeyExtensionPopup(context)

    const vaultPage = await context.newPage()
    try {
      await vaultPage.goto(simpleVaultBaseUrl)
      await waitForVaultAppMount(vaultPage)
      await waitForVaultInitialized(vaultPage)
      await createLocalVaultOnLogin(
        vaultPage,
        'Personal vault',
        'authenticated-shell',
      )
    } finally {
      await attachNookLogsForTest(vaultPage, testInfo)
    }
    const storeId = storeIdOfVaultYaml(
      await readLocalVaultYamlFromIdb(vaultPage),
    )

    // Keep Chromium's cache enabled until the vault needs its GitHub stub.
    const github = createLocalE2eGithubVaultStub()
    const repository: Parameters<typeof github.install>[1] = {
      repoName: GITHUB_REPO,
    }
    await github.install(vaultPage, repository)
    await connectGithubSyncProviderFromSettings(
      vaultPage,
      GITHUB_REPO,
      GITHUB_PAT,
    )

    const worker = await getServiceWorker(context)
    const extensionId = new URL(worker.url()).host
    await popupPage.close()
    const pairPopup = await context.newPage()
    await pairPopup.goto(
      `chrome-extension://${extensionId}/popup/index.html?intent=pair`,
    )
    await expect(pairPopup.getByTestId('connect-simple-vault-btn')).toBeVisible(
      { timeout: EXTENSION_UNLOCK_TIMEOUT_MS },
    )
    // The auth tab shares the vault tab's window, so Connect reuses that
    // Nook tab on the connect route instead of opening another.
    const connectPage = await reuseNookTabForConnect({
      context,
      nookPage: vaultPage,
      connect: () => pairPopup.getByTestId('connect-simple-vault-btn').click(),
    })
    const consent = await showKeyringConsent(connectPage)
    // The extension joins the keyring, never one vault alone.
    await expect(
      consent.getByTestId('extension-connect-diagram-keyring'),
    ).toBeVisible()

    await approveExtensionConnect(connectPage)

    // The approved vault is paired, and the keyring join did not fail.
    await expect
      .poll(
        async () =>
          Object.keys(await readExtensionStorage(context))
            .filter((key) => key.startsWith(PAIRING_GRANT_PREFIX))
            .map((key) => key.slice(PAIRING_GRANT_PREFIX.length)),
        { timeout: EXTENSION_UNLOCK_TIMEOUT_MS },
      )
      .toEqual([storeId])
    await expect(
      connectPage.locator('[data-extension-pairing-rejection-reason]'),
    ).toHaveCount(0)
  } finally {
    await context.close()
  }
})
