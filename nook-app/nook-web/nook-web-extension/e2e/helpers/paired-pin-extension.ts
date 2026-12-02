import {
  chromium,
  expect,
  type BrowserContext,
  type Page,
  type TestInfo,
} from '@playwright/test'
import { mkdir } from 'node:fs/promises'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { installMockPasskeyRuntime } from '../../../nook-web-app/e2e/passkey-mock'
import { openVaultPage } from '../../../nook-web-app/e2e/helpers/workspace-navigation'
import { belongs_to_simple_vault } from '../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import { resolveExtensionVaultTarget } from '../../scripts/vault-target'
import { MOCK_AUTH_DEFAULT_PIN } from '../mock-auth'
import {
  ensurePinProtectedPopup,
  installForcePinDeviceProtection,
} from './pin-device'
import {
  approveExtensionConnect,
  createWebsiteIdentityForConnect,
  leaveFirstRunReady,
  waitForExtensionPairingReady,
} from './extension-approval'
import { readExtensionPairingStorage } from './extension-pairing-storage'
import { reportExtensionBrowserErrors } from './browser-errors'
import { REAL_SIDE_PANEL_BROWSER_ARG } from './real-side-panel'

/** Local Simple Vault from playwright webServer / test-e2e.sh. */
const LOCAL_E2E_SIMPLE_VAULT_URL = 'http://127.0.0.1:5174/'

const rootDir = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  '../..',
)
const extensionDir =
  process.env.NOOK_EXTENSION_E2E_DIR || path.join(rootDir, 'dist')
const chromiumExecutablePath = ((v) => (v ? v : ''))(
  process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH?.trim(),
)
const setupStorageKey = 'nook:extension-setup'
const EXTENSION_TIMEOUT_MS = 45_000
const RUNTIME_RESPONSE_TIMEOUT_MS = 30_000

type SessionStatusResponse = {
  ok?: boolean
  error?: string
}

type SessionLockResponse = {
  ok?: boolean
  error?: string
  reason?: string
}

export type PairedPinExtension = {
  context: BrowserContext
  /** The browser profile; the real side panel is reached through it. */
  userDataDir: string
  extensionId: string
  popupPage: Page
  vaultPage: Page
  simpleVaultBaseUrl: string
  vaultName: string
}

async function getServiceWorker(context: BrowserContext) {
  const [serviceWorker] = context.serviceWorkers()
  if (serviceWorker) return serviceWorker
  return await context.waitForEvent('serviceworker', {
    timeout: EXTENSION_TIMEOUT_MS,
  })
}

export async function exerciseConcurrentSessionStatus({
  context,
  requestCount = 24,
}: {
  context: BrowserContext
  requestCount?: number
}): Promise<void> {
  const worker = await getServiceWorker(context)
  await worker.evaluate(async (count) => {
    const requests = Array.from(
      { length: count },
      () =>
        new Promise<void>((resolve, reject) => {
          globalThis.chrome.runtime.sendMessage(
            {
              type: 'nook:extension-session-status',
              payload: { queue: { kind: 'message-default' } },
            },
            (response?: SessionStatusResponse) => {
              const error = globalThis.chrome.runtime.lastError?.message
              if (error) {
                reject(new Error(error))
                return
              }
              if (response?.ok !== true) {
                reject(
                  new Error(
                    ((...[v = 'Concurrent session status failed.']) => v)(
                      response?.error,
                    ),
                  ),
                )
                return
              }
              resolve()
            },
          )
        }),
    )
    await Promise.all(requests)
  }, requestCount)
}

async function readExtensionStorage(context: BrowserContext) {
  const worker = await getServiceWorker(context)
  return readExtensionPairingStorage(worker)
}

async function advanceCreateVaultWizardToFinalStep(page: Page) {
  const chooser = page.getByTestId('login-create-vault-chooser')
  await expect(chooser).toBeVisible({ timeout: EXTENSION_TIMEOUT_MS })

  // First run starts by creating the identity; its name is asked once setup
  // keeps it on this browser.
  await expect(page.getByTestId('first-run-create-identity-btn')).toBeEnabled({
    timeout: EXTENSION_TIMEOUT_MS,
  })
}

export async function launchPairedPinExtension(
  testInfo: TestInfo,
  options?: { vaultName?: string; pin?: string },
): Promise<PairedPinExtension> {
  const [vaultName = 'Mock auth vault'] = [options?.vaultName]
  const [pin = MOCK_AUTH_DEFAULT_PIN] = [options?.pin]
  const { simpleVaultBaseUrl } = resolveExtensionVaultTarget(
    process.env.NOOK_EXTENSION_E2E_SIMPLE_VAULT_URL ||
      process.env.NOOK_EXTENSION_VAULT ||
      LOCAL_E2E_SIMPLE_VAULT_URL,
  )

  const userDataDir = testInfo.outputPath('chromium-profile-pin')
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
      REAL_SIDE_PANEL_BROWSER_ARG,
    ],
  })
  try {
    reportExtensionBrowserErrors(context)
    // Vault pages need a WebAuthn mock so LoginGate can boot under Chromium e2e.
    // Extension pages then force-hide PublicKeyCredential to take the PIN path.
    await context.addInitScript(installMockPasskeyRuntime)
    await context.addInitScript(installForcePinDeviceProtection)

    const worker = await getServiceWorker(context)
    const extensionId = new URL(worker.url()).host
    const popupPage = await context.newPage()
    await popupPage.goto(`chrome-extension://${extensionId}/popup/index.html`)
    await ensurePinProtectedPopup(popupPage, pin)

    const [simplePage] = await Promise.all([
      context.waitForEvent('page', { timeout: EXTENSION_TIMEOUT_MS }),
      popupPage.getByTestId('connect-simple-vault-btn').click(),
    ])
    await expect(simplePage).toHaveURL((url) =>
      belongs_to_simple_vault(simpleVaultBaseUrl, url.toString()),
    )

    const consent = simplePage.getByTestId('extension-connect-consent')
    const chooser = simplePage.getByTestId('login-create-vault-chooser')
    const invalidConnect = simplePage.getByTestId('extension-connect-invalid')
    const startup = simplePage.getByTestId('vault-startup-shell')
    const entry = chooser.or(consent).or(invalidConnect)
    await expect(
      startup.or(entry).filter({ visible: true }).first(),
    ).toBeVisible({
      timeout: EXTENSION_TIMEOUT_MS,
    })
    if (await startup.isVisible()) {
      // The startup shell precedes the downloaded application and its WASM.
      // Let this cold navigation complete within the enclosing test's budget.
      await startup.and(simplePage.locator('[data-state="loading"]')).waitFor({
        state: 'hidden',
        timeout: testInfo.timeout,
      })
      await expect(startup).toHaveCount(0)
    }
    await expect(entry).toBeVisible({ timeout: EXTENSION_TIMEOUT_MS })
    if (await invalidConnect.isVisible()) {
      throw new Error(
        `Extension connect request was rejected at ${simplePage.url()}`,
      )
    }

    if (!(await consent.isVisible())) {
      await advanceCreateVaultWizardToFinalStep(simplePage)
      // The website's own passkey makes its key; the extension keeps its PIN.
      await createWebsiteIdentityForConnect(simplePage, vaultName)
    }
    await approveExtensionConnect(simplePage)
    await waitForExtensionPairingReady(
      simplePage,
      async () => {
        const storage = await readExtensionStorage(context)
        return storage[setupStorageKey]
      },
      vaultName,
    )

    await leaveFirstRunReady(simplePage)
    // The first vault's setup ends on the identities; callers use the vault.
    await openVaultPage(simplePage)
    await expect(simplePage.getByTestId('authenticated-shell')).toBeVisible({
      timeout: EXTENSION_TIMEOUT_MS,
    })
    return {
      context,
      userDataDir,
      extensionId,
      popupPage,
      vaultPage: simplePage,
      simpleVaultBaseUrl,
      vaultName,
    }
  } catch (failure) {
    // This context has not been handed to the caller. Retain the visible
    // pairing state before closing it, without replacing the original error.
    await Promise.allSettled(
      context.pages().map(async (page) => {
        const screenshot = await page.screenshot({ timeout: 5000 })
        await testInfo.attach('extension-pairing-failure', {
          body: screenshot,
          contentType: 'image/png',
        })
      }),
    )
    await context.close().catch(() => {})
    throw failure
  }
}

export async function saveVaultLogin(
  vaultPage: Page,
  websiteOrigin: string,
  username: string,
  password: string,
): Promise<void> {
  await vaultPage.getByTestId('add-secret-btn').click()
  await vaultPage.getByTestId('item-type-login').click()
  await vaultPage.getByTestId('secret-label').fill(websiteOrigin)
  await vaultPage.getByTestId('login-username').fill(username)
  await vaultPage.getByTestId('secret-value').fill(password)
  await vaultPage.getByTestId('save-secret-btn').click()
  await expect(
    vaultPage.getByTestId('vault-group-login').getByTestId('secret-row').last(),
  ).toBeVisible({ timeout: 15_000 })
  const context = vaultPage.context()
  const extensionId = new URL((await getServiceWorker(context)).url()).host
  await unlockExtensionPopupPin(context, extensionId)
}

export async function saveVaultAuthenticator(
  vaultPage: Page,
  issuer: string,
  account: string,
  secret: string,
  website = '',
): Promise<void> {
  await vaultPage.getByTestId('add-secret-btn').click()
  await vaultPage.getByTestId('item-type-authenticator').click()
  await vaultPage.getByTestId('authenticator-issuer').fill(issuer)
  await vaultPage.getByTestId('authenticator-account').fill(account)
  if (website)
    await vaultPage.getByTestId('authenticator-website').fill(website)
  await vaultPage.getByTestId('authenticator-secret').fill(secret)
  await vaultPage.getByTestId('save-secret-btn').click()
  await expect(
    vaultPage
      .getByTestId('vault-group-authenticator')
      .getByTestId('secret-row')
      .last(),
  ).toBeVisible({ timeout: 15_000 })
  const context = vaultPage.context()
  const extensionId = new URL((await getServiceWorker(context)).url()).host
  await unlockExtensionPopupPin(context, extensionId)
}

/** Force-lock the extension device session (same path as idle expiry). */
export async function lockExtensionSession(
  context: BrowserContext,
): Promise<void> {
  const worker = await getServiceWorker(context)
  const extensionId = new URL(worker.url()).host
  const popupPage = await context.newPage()
  try {
    await popupPage.goto(`chrome-extension://${extensionId}/popup/index.html`)
    const result = await popupPage.evaluate(async (responseTimeoutMs) => {
      const sendRuntimeMessage = <Response>(
        message: unknown,
        purpose: string,
      ): Promise<Response> =>
        new Promise<Response>((resolve, reject) => {
          let completed = false
          const timeout = window.setTimeout(() => {
            completed = true
            reject(
              new Error(
                `Timed out waiting for ${purpose} after ${responseTimeoutMs}ms.`,
              ),
            )
          }, responseTimeoutMs)
          globalThis.chrome.runtime.sendMessage(
            message,
            (response?: Response) => {
              if (completed) return
              completed = true
              window.clearTimeout(timeout)
              const runtimeError = globalThis.chrome.runtime.lastError?.message
              if (runtimeError) {
                reject(new Error(`${purpose}: ${runtimeError}`))
                return
              }
              if (!response) {
                reject(new Error(`${purpose}: no runtime response`))
                return
              }
              resolve(response)
            },
          )
        })

      await sendRuntimeMessage<SessionStatusResponse>(
        { type: 'nook:ensure-extension-session-runtime' },
        'extension session startup',
      )
      const activeSessionRequests = Array.from({ length: 24 }, () =>
        sendRuntimeMessage<unknown>(
          {
            type: 'nook:extension-session-status',
            payload: { queue: { kind: 'message-default' } },
          },
          'active extension session status request',
        ),
      )
      // Locking can close these in-flight status ports. They add concurrency
      // pressure but their responses are not part of the lock result.
      const settledStatusRequests = Promise.allSettled(activeSessionRequests)
      const lockResult = await sendRuntimeMessage<SessionLockResponse>(
        { type: 'nook:extension-session-lock' },
        'extension session lock',
      )
      await settledStatusRequests
      return lockResult
    }, RUNTIME_RESPONSE_TIMEOUT_MS)
    if (result?.ok !== true) {
      throw new Error(
        `Failed to lock extension session: ${((...[v = 'unknown']) => v)(((...[v = result?.reason]) => v)(result?.error))}`,
      )
    }
  } finally {
    await popupPage.close()
  }
  // Offscreen teardown is async after the lock ack.
  await new Promise((resolve) => setTimeout(resolve, 500))
}

export async function waitForExtensionPopupEntrySurface(
  popupPage: Page,
): Promise<void> {
  const pinUnlock = popupPage.getByTestId('device-protection-pin-unlock-btn')
  const companionHome = popupPage.getByTestId('extension-toolbar-menu')
  const runtimeError = popupPage.getByTestId('extension-runtime-error')
  await expect(
    pinUnlock.or(companionHome).or(runtimeError).first(),
  ).toBeVisible({ timeout: EXTENSION_TIMEOUT_MS })

  if (await runtimeError.isVisible()) {
    const errorText = (await runtimeError.innerText()).trim()
    throw new Error(
      errorText
        ? `Extension popup failed to initialize: ${errorText}`
        : 'Extension popup failed to initialize.',
    )
  }
}

export async function unlockExtensionPopupPin(
  context: BrowserContext,
  extensionId: string,
  pin = MOCK_AUTH_DEFAULT_PIN,
): Promise<void> {
  const popupPage = await context.newPage()
  try {
    await popupPage.goto(`chrome-extension://${extensionId}/popup/index.html`)
    await waitForExtensionPopupEntrySurface(popupPage)
    await ensurePinProtectedPopup(popupPage, pin)
  } finally {
    await popupPage.close()
  }
}
