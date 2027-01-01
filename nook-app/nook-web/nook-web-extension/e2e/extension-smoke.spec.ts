import { expectCompactExtension } from './helpers/compact-extension'
import type { ExtensionPairingReceipt } from './helpers/extension-approval'
import { chromium, expect, test } from '@playwright/test'
import { mkdir, readFile } from 'node:fs/promises'
import path from 'node:path'
import {
  advanceCreateVaultWizardToFinalStep,
  attachNookLogsForTest,
  connectedSetupState,
  extensionDir,
  getServiceWorker,
  installMockPasskeyRuntime,
  launchExtensionContext,
  e2eSentinelVaultBaseUrl,
  openSimpleVaultConnection,
  EXTENSION_UNLOCK_TIMEOUT_MS,
  pairingGrantStorageKey,
  readExtensionPersistenceSnapshot,
  readExtensionStorage,
  sendExternalMessage,
  setupPasskeyExtensionPopup,
  setupStorageKey,
  simpleVaultBaseUrl,
  startLoginServer,
  waitForExtensionPairingReady,
  writeExtensionStorage,
  type ExtensionPairingApprovedMessage,
} from './helpers/extension-smoke-runtime'
import {
  belongs_to_sentinel_vault,
  belongs_to_simple_vault,
  simple_vault_url,
} from '../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import { ExtensionConnectScope } from '../../nook-web-shared/src/extension/extension-connect-scope'
import { ensurePasskeyProtectedPopup } from './helpers/passkey-device'
import {
  approveExtensionConnect,
  createWebsiteKeyringForConnect,
  leaveFirstRunReady,
} from './helpers/extension-approval'
import { lockExtensionSession } from './helpers/paired-passkey-extension'
import { unlockExtensionThroughCompanion } from './helpers/paired-vault-companion-unlock'
import { ExtensionSessionMessageType } from '../src/offscreen/session-message-dispatch'
import { ExtensionPairingApprovedMessageType } from '../../nook-web-shared/src/extension/runtime-messages'
import { waitForVaultInitialized } from '../../nook-web-app/e2e/helpers/settings-auth'
import { waitForVaultAppMount } from '../../nook-web-app/e2e/helpers/vault-runtime'
import {
  openKeyringsPage,
  openVaultPage,
} from '../../nook-web-app/e2e/helpers/workspace-navigation'

const chromiumExecutablePath = ((v) => (v ? v : ''))(
  process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH?.trim(),
)

test('sets up the extension device first and sends its public keys to Simple Vault', async ({
  browserName,
}, testInfo) => {
  test.skip(browserName !== 'chromium', 'Chrome extensions require Chromium')

  const manifestText = await readFile(
    path.join(extensionDir, 'manifest.json'),
    'utf8',
  )
  // The toolbar button opens the side panel; there is no popup.
  expect(manifestText).not.toMatch(/"default_popup"/u)
  expect(manifestText).toMatch(
    /"side_panel"\s*:\s*\{\s*"default_path"\s*:\s*"side-panel\/index\.html"/u,
  )

  const loginServer = await startLoginServer()
  const userDataDir = testInfo.outputPath('chromium-profile')
  const context = await launchExtensionContext(userDataDir)

  try {
    const worker = await getServiceWorker(context)
    const extensionId = new URL(worker.url()).host

    const popupPage = await context.newPage()
    await popupPage.goto(`chrome-extension://${extensionId}/popup/index.html`)
    await expect(popupPage.getByTestId('extension-device-setup')).toBeVisible()
    // Setup shows what connects to what: the passkey opens this extension,
    // and the vaults follow in step 2.
    await expect(popupPage.getByTestId('device-setup-chain')).toHaveAttribute(
      'data-key',
      'passkey',
    )
    await expect(popupPage.getByTestId('device-setup-chain')).toHaveAttribute(
      'aria-label',
      'Your passkey connects to this extension. Your keyring comes next.',
    )
    await expect(
      popupPage.getByTestId('device-protection-use-existing-choice'),
    ).toHaveText('Use my passkey')
    await expect(
      popupPage.getByTestId('device-protection-create-new-choice'),
    ).toHaveText('Create a new passkey')
    await expect(
      popupPage.getByTestId('device-protection-setup-btn'),
    ).toBeHidden()

    await popupPage.getByTestId('device-protection-create-new-choice').click()
    await expect(
      popupPage.getByTestId('device-protection-setup-btn'),
    ).toHaveText('Create passkey')
    await expect(
      popupPage.getByTestId('device-protection-use-existing-choice'),
    ).toBeVisible()

    await expectCompactExtension(popupPage)

    // The extension opens the pairing tab, so its first navigation needs a
    // context route. Release it before the side panel launches the real app.
    const connectUrl = new URL(
      simple_vault_url(simpleVaultBaseUrl, 'extension-connect'),
    )
    const pairingRoute = await context.route(
      `${connectUrl.href}?**`,
      (route) => {
        const response: Parameters<typeof route.fulfill>[0] = {
          contentType: 'text/html',
          body: '<!doctype html><html><body><h1>Simple Vault</h1></body></html>',
        }
        switch (route.request().resourceType()) {
          case 'document':
            return route.fulfill(response)
          default:
            return route.continue()
        }
      },
    )
    const openedConnectPage = context.waitForEvent('page', { timeout: 30_000 })
    // The requesting page names its own window; the reply names the tab.
    const pairingReply = await popupPage.evaluate(async () => {
      const current = await chrome.windows.getCurrent()
      return new Promise<unknown>((resolve) => {
        chrome.runtime.sendMessage(
          {
            type: 'nook:begin-extension-pairing',
            payload: {
              deviceId: 'device-popup-e2e',
              devicePublicKey: 'age1popup',
              deviceSigningPublicKey: 'popup-signing-key',
              deviceLabel: 'Nook Extension - Chromium test profile',
              windowId: current.id,
              connectId: 'connect-popup-e2e',
            },
          },
          resolve,
        )
      })
    })
    expect(pairingReply).toEqual({ ok: true, tabId: expect.any(Number) })
    const simplePage = await openedConnectPage
    await expect(simplePage).toHaveURL((url) => {
      return (
        belongs_to_simple_vault(simpleVaultBaseUrl, url.href) &&
        url.origin === connectUrl.origin &&
        url.pathname === connectUrl.pathname &&
        url.searchParams.get('extension_id') === extensionId &&
        url.searchParams.get('device_id') === 'device-popup-e2e' &&
        url.searchParams.get('device_public_key') === 'age1popup' &&
        url.searchParams.get('device_signing_public_key') ===
          'popup-signing-key' &&
        url.searchParams.get('connect_id') === 'connect-popup-e2e' &&
        url.searchParams.get('scopes') ===
          'vault-access,password-filling,passkey-management,sync-provider-credentials' &&
        // No start choice rides along: the page owns create and join.
        url.hash === '' &&
        !url.searchParams.has('vault_name')
      )
    })
    await pairingRoute.dispose()

    const readCompanionTabs = async () =>
      worker.evaluate(
        async ({ popupUrl, connectionUrl }) => {
          const contexts = await chrome.runtime.getContexts({
            contextTypes: [chrome.runtime.ContextType.TAB],
          })
          const popupContext = contexts.find(
            (candidate) => candidate.documentUrl === popupUrl,
          )
          const tabs = await chrome.tabs.query({})
          const connectionTab = tabs.find(
            (candidate) => candidate.url === connectionUrl,
          )
          if (
            typeof popupContext?.tabId !== 'number' ||
            typeof popupContext.windowId !== 'number' ||
            typeof connectionTab?.id !== 'number' ||
            typeof connectionTab.windowId !== 'number'
          ) {
            return { kind: 'tabs-not-observed' as const }
          }
          const popupTab = await chrome.tabs.get(popupContext.tabId)
          const popupWindow = await chrome.windows.get(popupTab.windowId)
          return {
            kind: 'observed' as const,
            popupTabId: popupTab.id,
            popupWindowId: popupTab.windowId,
            popupActive: popupTab.active,
            popupWindowFocused: popupWindow.focused,
            connectionTabId: connectionTab.id,
            connectionWindowId: connectionTab.windowId,
          }
        },
        { popupUrl: popupPage.url(), connectionUrl: simplePage.url() },
      )

    const tabsBeforeLaunch = await readCompanionTabs()
    if (tabsBeforeLaunch.kind !== 'observed') {
      throw new Error('Could not identify the popup and connection tabs.')
    }
    if (
      tabsBeforeLaunch.popupWindowId !== tabsBeforeLaunch.connectionWindowId
    ) {
      await worker.evaluate(
        async ({ tabId, windowId }) => {
          await chrome.tabs.move(tabId, { windowId, index: -1 })
        },
        {
          tabId: tabsBeforeLaunch.connectionTabId,
          windowId: tabsBeforeLaunch.popupWindowId,
        },
      )
    }
    const launcherSourceTabs = await readCompanionTabs()
    if (launcherSourceTabs.kind !== 'observed') {
      throw new Error('Could not verify the companion launch source tabs.')
    }
    expect(launcherSourceTabs.popupWindowId).toBe(
      launcherSourceTabs.connectionWindowId,
    )
    const pageCountBeforeLaunch = context.pages().length
    expect(
      await sendExternalMessage(simplePage, extensionId, {
        type: 'nook:open-companion-launcher',
      }),
    ).toEqual({ ok: true })
    const companionLauncherUrl = `chrome-extension://${extensionId}/popup/index.html`
    const tabsAfterLaunch = await readCompanionTabs()
    if (tabsAfterLaunch.kind !== 'observed') {
      throw new Error('Could not verify the reused companion tab.')
    }
    expect(tabsAfterLaunch.popupTabId).toBe(launcherSourceTabs.popupTabId)
    expect(tabsAfterLaunch.connectionTabId).toBe(
      launcherSourceTabs.connectionTabId,
    )
    expect(tabsAfterLaunch.popupWindowId).toBe(
      launcherSourceTabs.connectionWindowId,
    )
    expect(tabsAfterLaunch.connectionWindowId).toBe(
      tabsAfterLaunch.popupWindowId,
    )
    expect(tabsAfterLaunch.popupActive).toBe(true)
    expect(tabsAfterLaunch.popupWindowFocused).toBe(true)
    expect(context.pages()).toHaveLength(pageCountBeforeLaunch)
    await expect(popupPage).toHaveURL(companionLauncherUrl)
    expect(
      context.pages().filter((page) => page.url() === companionLauncherUrl),
    ).toHaveLength(1)
    await expect(popupPage.getByTestId('extension-device-setup')).toBeVisible()
    await popupPage.close()

    const extensionStorageBeforeStatus = await readExtensionStorage(context)
    expect(Object.hasOwn(extensionStorageBeforeStatus, setupStorageKey)).toBe(
      false,
    )

    const loginPage = await context.newPage()
    await loginPage.goto(`${loginServer.origin}/login`)
    const widget = loginPage.locator('#nook-auth-widget')
    await expect(widget).toBeVisible()
    // Without a connected vault the widget offers the connect, never Sign in.
    await expect(widget.getByText('Connect Nook to your vault')).toBeVisible()
    await expect(
      widget.getByText(
        'Nook fills and saves logins only from a connected vault.',
      ),
    ).toBeVisible()
    await expect(widget.getByText('localhost')).toBeVisible()
    const vaultStatus = widget.getByTestId('nook-auth-gate-vault-status')
    await expect(vaultStatus).toHaveText('Vault not connected')
    await expect(vaultStatus).toHaveAttribute(
      'data-state',
      'vault-not-connected',
    )
    await expect(
      widget.getByRole('button', { name: 'Connect vault' }),
    ).toBeVisible()
    await expect(widget.getByRole('button', { name: 'Not now' })).toBeVisible()
    await expect(widget.getByRole('button', { name: 'Sign in' })).toHaveCount(0)
    // One action on the page: the vault opens from the side panel.
    await expect(
      widget.getByRole('button', { name: 'Open vault' }),
    ).toHaveCount(0)

    const hiddenHeaderLoginPage = await context.newPage()
    await hiddenHeaderLoginPage.goto(
      `${loginServer.origin}/login-with-hidden-header`,
    )
    const hiddenHeaderWidget =
      hiddenHeaderLoginPage.locator('#nook-auth-widget')
    await expect(
      hiddenHeaderWidget.getByText('Connect Nook to your vault'),
    ).toBeVisible()
    await expect(
      hiddenHeaderWidget.getByRole('button', { name: 'Connect vault' }),
    ).toBeVisible()
    await expect(hiddenHeaderWidget.getByText('Manual checkpoint')).toHaveCount(
      0,
    )

    await widget.evaluate((host) => {
      host.shadowRoot
        ?.querySelector<HTMLButtonElement>('button.primary-button')
        ?.click()
    })
    // An untrusted click starts nothing.
    await expect(widget.getByText('Connect Nook to your vault')).toBeVisible()

    await widget.getByRole('button', { name: 'Collapse Nook' }).click()
    await expect(
      widget.getByRole('button', { name: 'Connect vault' }),
    ).toBeHidden()
    await expect(
      widget
        .getByTestId('nook-auth-gate-expand')
        .getByText('Nook Pilot', { exact: true }),
    ).toBeVisible()
    await expect(
      widget.getByRole('button', { name: 'Expand Nook: Nook Pilot' }),
    ).toBeVisible()
    await widget.getByTestId('nook-auth-gate-expand').click()
    await expect(
      widget.getByRole('button', { name: 'Connect vault' }),
    ).toBeVisible()

    // The toolbar button opens the side panel; here its page runs in a tab.
    // Before setup it runs the shared ceremony, with Open vault in its header.
    const sidePanel = await context.newPage()
    await sidePanel.goto(
      `chrome-extension://${extensionId}/side-panel/index.html`,
    )
    await expect(sidePanel.getByTestId('side-panel-state')).toHaveText(
      'Not set up',
    )
    await expect(
      sidePanel.getByTestId('device-protection-use-existing-choice'),
    ).toHaveText('Use my passkey')
    await expect(
      sidePanel.getByTestId('device-protection-create-new-choice'),
    ).toBeVisible()
    await expect(sidePanel.getByTestId('side-panel-lock')).toHaveCount(0)
    await expect(sidePanel.getByTestId('side-panel-manage')).toHaveCount(0)
    const openedVault = context.waitForEvent('page')
    await sidePanel.getByTestId('side-panel-open-vault').click()
    const vaultPage = await openedVault
    // Check the committed URL before collecting app logs. Playwright's
    // toHaveURL(predicate) also waits for the document load event.
    await expect
      .poll(() => belongs_to_simple_vault(simpleVaultBaseUrl, vaultPage.url()))
      .toBe(true)
    try {
      // The page event precedes the dynamic app import. The vault becomes
      // observable on mount and canonicalizes its URL during initialization.
      await waitForVaultAppMount(vaultPage)
      await waitForVaultInitialized(vaultPage)
      await expect(vaultPage).toHaveURL(
        simple_vault_url(simpleVaultBaseUrl, 'vault'),
      )
    } finally {
      await attachNookLogsForTest(vaultPage, testInfo)
    }
    // Opening a page never closes the panel.
    expect(sidePanel.isClosed()).toBe(false)
    await expect(sidePanel.getByTestId('side-panel-alert')).toHaveCount(0)

    const signupPage = await context.newPage()
    await signupPage.goto(`${loginServer.origin}/signup`)
    const signupWidget = signupPage.locator('#nook-auth-widget')
    await expect(signupWidget.getByText('Nook Pilot · 2/5')).toBeVisible()
    await expect(signupWidget.getByText('Signup detected')).toBeVisible()
    // The close button is how the person takes over; no second control.
    await expect(
      signupWidget.getByRole('button', { name: 'Take over' }),
    ).toHaveCount(0)
    await signupWidget.evaluate((host) => {
      host.shadowRoot
        ?.querySelector<HTMLButtonElement>('button.primary-button')
        ?.click()
    })
    await expect(signupWidget.getByText('Signup detected')).toBeVisible()

    const otpPage = await context.newPage()
    await otpPage.goto(`${loginServer.origin}/otp`)
    const otpWidget = otpPage.locator('#nook-auth-widget')
    await expect(
      otpWidget.getByRole('button', { name: 'Connect vault' }),
    ).toBeVisible()

    const hiddenOtpPage = await context.newPage()
    await hiddenOtpPage.goto(`${loginServer.origin}/otp-hidden`)
    const hiddenOtpWidget = hiddenOtpPage.locator('#nook-auth-widget')
    await expect(hiddenOtpWidget).toHaveCount(0)
    await hiddenOtpPage
      .getByRole('button', { name: 'Continue to verification' })
      .click()
    await expect(
      hiddenOtpWidget.getByRole('button', { name: 'Connect vault' }),
    ).toBeVisible()

    const combinedPage = await context.newPage()
    await combinedPage.goto(`${loginServer.origin}/combined`)
    const combinedWidget = combinedPage.locator('#nook-auth-widget')
    await expect(
      combinedWidget.getByRole('button', { name: 'Connect vault' }),
    ).toBeVisible()

    const spaPage = await context.newPage()
    await spaPage.goto(`${loginServer.origin}/spa`)
    const spaWidget = spaPage.locator('#nook-auth-widget')
    await expect(
      spaWidget.getByRole('button', { name: 'Connect vault' }),
    ).toBeVisible()
    await spaPage.getByRole('button', { name: 'Next' }).click()
    await expect(
      spaWidget.getByRole('button', { name: 'Connect vault' }),
    ).toBeVisible()

    const microsoftPage = await context.newPage()
    await microsoftPage.goto(`${loginServer.origin}/microsoft`)
    const microsoftWidget = microsoftPage.locator('#nook-auth-widget')
    await expect(
      microsoftWidget.getByRole('button', { name: 'Connect vault' }),
    ).toBeVisible()
    await expect(microsoftPage.locator('#usernameEntry')).toBeVisible()

    const slackPage = await context.newPage()
    await slackPage.goto(`${loginServer.origin}/slack`)
    const slackWidget = slackPage.locator('#nook-auth-widget')
    await expect(
      slackWidget.getByRole('button', { name: 'Connect vault' }),
    ).toBeVisible()
    await expect(slackPage.locator('[data-qa="login_email"]')).toBeVisible()

    const tier1Sites: Array<{ path: string; field: string }> = [
      { path: '/facebook', field: '[name="email"]' },
      { path: '/google', field: '[name="identifier"]' },
      { path: '/apple', field: '#account_name_text_field' },
      { path: '/amazon', field: '[name="email"]' },
      { path: '/github', field: '[name="login"]' },
      {
        path: '/login/',
        field:
          '[data-testid="linkedin-active-surface"] [autocomplete~="username" i]',
      },
      { path: '/x', field: '[name="username_or_email"]' },
    ]
    for (const site of tier1Sites) {
      const page = await context.newPage()
      await page.goto(`${loginServer.origin}${site.path}`)
      const widget = page.locator('#nook-auth-widget')
      await expect(
        widget.getByRole('button', { name: 'Connect vault' }),
      ).toBeVisible()
      await expect(page.locator(site.field)).toBeVisible()
      await page.close()
    }

    const sentinelPage = await context.newPage()
    const sentinelUrl = e2eSentinelVaultBaseUrl()
    expect(belongs_to_sentinel_vault(simpleVaultBaseUrl, sentinelUrl)).toBe(
      true,
    )
    const sentinelRoute = await sentinelPage.route(sentinelUrl, (route) => {
      const response: Parameters<typeof route.fulfill>[0] = {
        contentType: 'text/html',
        body: '<form><input autocomplete="username"><input type="password"></form>',
      }
      switch (route.request().resourceType()) {
        case 'document':
          return route.fulfill(response)
        default:
          return route.continue()
      }
    })
    await sentinelPage.goto(sentinelUrl)
    await sentinelRoute.dispose()
    await expect(sentinelPage.locator('input[type="password"]')).toBeVisible()
    await expect(sentinelPage.locator('#nook-auth-widget')).toHaveCount(0)

    // An approval adds the extension to a keyring: one without the
    // keyring's log is refused before anything is stored.
    const keyringApproval: ExtensionPairingApprovedMessage = {
      type: ExtensionPairingApprovedMessageType.NookExtensionPairingApproved,
      payload: {
        deviceId: 'device-e2e',
        devicePublicKey: 'age1extension',
        deviceSigningPublicKey: 'extension-signing-key',
        deviceLabel: 'Nook Extension - Chromium test profile',
        approvedAt: 1_783_373_640_000,
        scopes: [
          ExtensionConnectScope.VaultAccess,
          ExtensionConnectScope.PasswordFilling,
        ],
        identityId: 'identity-e2e',
        identityLabel: 'Personal',
        identityEvents: ['synthetic-identity-event'],
        // No vault: the refusals below come from the keyring alone.
        vaults: [],
        providers: { apps: [] },
      },
    }
    const persistenceBeforeRefusals =
      await readExtensionPersistenceSnapshot(worker)
    const withoutLog = {
      ...keyringApproval,
      payload: { ...keyringApproval.payload, identityEvents: [] },
    }
    expect(
      await sendExternalMessage(simplePage, extensionId, withoutLog),
    ).toEqual({ ok: false, reason: 'invalid-pairing-grant-keyring' })
    const withoutProviders = {
      ...keyringApproval,
      payload: Object.fromEntries(
        Object.entries(keyringApproval.payload).filter(
          ([field]) => field !== 'providers',
        ),
      ),
    }
    expect(
      await sendExternalMessage(simplePage, extensionId, withoutProviders),
    ).toEqual({ ok: false, reason: 'invalid-pairing-grant-providers' })
    expect(await readExtensionPersistenceSnapshot(worker)).toEqual(
      persistenceBeforeRefusals,
    )

    // A keyring log that does not list this extension is not joined, and
    // a join that fails stores nothing: no keyring, no vault.
    expect(
      await sendExternalMessage(simplePage, extensionId, keyringApproval),
    ).toEqual({ ok: false, reason: 'identity-join-failed' })

    const storage = await readExtensionStorage(context)
    expect(Object.hasOwn(storage, 'nook:extension-keyring:identity-e2e')).toBe(
      false,
    )
    expect(Object.hasOwn(storage, pairingGrantStorageKey)).toBe(false)
    expect(Object.hasOwn(storage, setupStorageKey)).toBe(false)
  } finally {
    await context.close()
    await loginServer.close()
  }
})

test('keeps the extension in its keyring while the website locks it out and deletes its vault', async ({
  browserName,
}, testInfo) => {
  test.skip(browserName !== 'chromium', 'Chrome extensions require Chromium')
  testInfo.setTimeout(180_000)

  const userDataDir = testInfo.outputPath('chromium-profile-unpair')
  const context = await launchExtensionContext(userDataDir)
  await context.addInitScript(installMockPasskeyRuntime)

  try {
    const popupPage = await setupPasskeyExtensionPopup(context)
    const extensionId = new URL(popupPage.url()).host
    const simplePage = await openSimpleVaultConnection(context, popupPage)

    await advanceCreateVaultWizardToFinalStep(simplePage)
    await createWebsiteKeyringForConnect(simplePage, 'Unpair test vault')

    await approveExtensionConnect(simplePage)
    const receipt: ExtensionPairingReceipt = {
      vaultPage: simplePage,
      worker: await getServiceWorker(context),
      vaultName: 'Unpair test vault',
    }
    await waitForExtensionPairingReady(receipt)
    await expect(
      simplePage.getByTestId('extension-connect-consent'),
    ).toHaveCount(0)
    await expect(simplePage).toHaveURL((url) =>
      url.pathname.endsWith('/identities'),
    )
    await leaveFirstRunReady(simplePage)
    // The first run ends on the keyrings page; the vault's shell opens there.
    await openVaultPage(simplePage)
    await expect(simplePage.getByTestId('authenticated-shell')).toBeVisible()

    // The website holds its own key: locking the extension leaves this page
    // open, and its next local vault needs nothing from the extension.
    await lockExtensionSession(context)
    await expect(simplePage.getByTestId('authenticated-shell')).toBeVisible()
    await openKeyringsPage(simplePage)
    const unlockedCard = simplePage
      .locator('[data-testid="keyring-card"][data-status="unlocked"]')
      .first()
    await expect(unlockedCard).toBeVisible({
      timeout: EXTENSION_UNLOCK_TIMEOUT_MS,
    })
    await unlockedCard.getByTestId('keyring-new-vault').click()
    await simplePage
      .getByTestId('login-vault-name-input')
      .fill('Second local vault')
    await simplePage.getByTestId('login-create-additional-vault-btn').click()
    // The new vault opens on the keyrings page, beside its card.
    await expect(
      simplePage
        .locator('[data-testid="keyring-vault-row"][data-state="open"]')
        .or(simplePage.getByTestId('vault-panel'))
        .first(),
    ).toBeVisible({ timeout: EXTENSION_UNLOCK_TIMEOUT_MS })

    const companionUnlock: Parameters<
      typeof unlockExtensionThroughCompanion
    >[0] = { context, extensionId }
    await unlockExtensionThroughCompanion(companionUnlock)
    await simplePage
      .locator(
        '[data-testid="keyring-card"][data-status="unlocked"] [data-testid="keyring-overview-toggle"]',
      )
      .first()
      .click()
    await simplePage.getByTestId('overview-browser-settings').click()
    await simplePage.getByTestId('delete-local-vault-button').click()
    await simplePage.getByTestId('delete-local-vault-confirm').click()

    // A cleared browser starts over at setup.
    await expect(simplePage).toHaveURL((url) => url.pathname === '/setup', {
      timeout: 15_000,
    })

    const storageAfterWebsiteDeletion = await readExtensionStorage(context)
    expect(storageAfterWebsiteDeletion[setupStorageKey]).toMatchObject({
      status: 'ready',
      selectedVaultName: 'Unpair test vault',
    })
    expect(
      Object.keys(storageAfterWebsiteDeletion).filter((key) =>
        key.startsWith('nook:extension-pairing-grant:'),
      ),
    ).toHaveLength(1)
  } finally {
    await context.close()
  }
})

test('shows extension unlock when a paired device identity is unavailable', async ({
  browserName,
}, testInfo) => {
  test.skip(browserName !== 'chromium', 'Chrome extensions require Chromium')

  const userDataDir = testInfo.outputPath('chromium-profile')
  await mkdir(userDataDir, { recursive: true })
  const context = await chromium.launchPersistentContext(userDataDir, {
    channel: 'chromium',
    headless: true,
    ...(chromiumExecutablePath
      ? { executablePath: chromiumExecutablePath }
      : {}),
    args: [
      `--disable-extensions-except=${extensionDir}`,
      `--load-extension=${extensionDir}`,
    ],
  })

  try {
    const worker = await getServiceWorker(context)
    const extensionId = new URL(worker.url()).host
    const popupPage = await context.newPage()
    await popupPage.goto(`chrome-extension://${extensionId}/popup/index.html`)
    await writeExtensionStorage(popupPage, {
      [setupStorageKey]: connectedSetupState,
    })
    await popupPage.reload()

    await expect(popupPage.getByTestId('extension-device-setup')).toBeVisible()
    await expect(popupPage.getByTestId('open-simple-vault-btn')).toHaveCount(0)
  } finally {
    await context.close()
  }
})

test('translates malformed device-action responses in the popup', async ({
  browserName,
}, testInfo) => {
  test.skip(browserName !== 'chromium', 'Chrome extensions require Chromium')

  const userDataDir = testInfo.outputPath('chromium-profile-translated-error')
  const context = await launchExtensionContext(userDataDir)
  await context.addInitScript(installMockPasskeyRuntime)

  try {
    const worker = await getServiceWorker(context)
    const extensionId = new URL(worker.url()).host
    const popupPage = await context.newPage()
    await popupPage.goto(`chrome-extension://${extensionId}/popup/index.html`)
    await ensurePasskeyProtectedPopup(popupPage)
    await lockExtensionSession(context)
    await popupPage.evaluate(() => {
      localStorage.setItem('nook_locale', 'ru')
    })
    await popupPage.reload()
    await expect(
      popupPage.getByTestId('device-protection-unlock-btn'),
    ).toBeVisible()

    await popupPage.evaluate(
      (unlockMessageType: ExtensionSessionMessageType) => {
        type MalformedDeviceResponse = {
          ok: true
          device: {
            deviceId: string
            devicePublicKey: string
            deviceSigningPublicKey: string
          }
        }
        type UnlockPasskeyRuntimeMessage = {
          type: ExtensionSessionMessageType
        }
        type UnlockPasskeyRuntimeCallback = (
          response: MalformedDeviceResponse,
        ) => void
        type UnlockPasskeyRuntimeArguments =
          | [message: UnlockPasskeyRuntimeMessage]
          | [
              message: UnlockPasskeyRuntimeMessage,
              callback: UnlockPasskeyRuntimeCallback,
            ]
        const runtime = globalThis.chrome.runtime
        const originalSendMessage = runtime.sendMessage.bind(runtime)
        const descriptor: PropertyDescriptor = {
          configurable: true,
          value(...args: UnlockPasskeyRuntimeArguments) {
            const [message, callback] = args
            if (message.type === unlockMessageType && callback) {
              const malformedResponse: MalformedDeviceResponse = {
                ok: true,
                device: {
                  deviceId: '',
                  devicePublicKey: '',
                  deviceSigningPublicKey: '',
                },
              }
              callback(malformedResponse)
              return
            }
            if (callback) {
              originalSendMessage(message, callback)
              return
            }
            return originalSendMessage(message)
          },
        }
        Object.defineProperty(runtime, 'sendMessage', descriptor)
      },
      ExtensionSessionMessageType.UnlockPasskey,
    )

    await popupPage.getByTestId('device-protection-unlock-btn').click()
    const error = popupPage.getByTestId('device-protection-error')
    await expect(error).toHaveText(
      'Не удалось разблокировать устройство. Попробуйте ещё раз с ключом доступа, которым вы его защитили.',
    )
    await expect(error).not.toContainText(
      'Extension session returned malformed device identity.',
    )
  } finally {
    await context.close()
  }
})
