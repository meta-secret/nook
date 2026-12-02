import type { StorageProvider } from '$app-wasm'
import { expect, type Page } from '@playwright/test'
import { deviceProtectionButtonReady } from './device-protection-readiness'
import type { ProviderLoadOptions } from '$lib/vault/providers.svelte'
import { E2E_OAUTH_ONBOARD_PROVIDER } from './auth-providers'
import {
  AuthenticatedWorkspaceObservation,
  AuthenticatedWorkspaceState,
  type AuthenticatedWorkspaceVisibility,
} from './authenticated-workspace'
import { keepVaultIdleLockDisabled } from './device-enrollment'
import { ENROLLMENT_UNLOCK_TIMEOUT_MS, UI_TIMEOUT_MS } from './environment'
import {
  beginAddSyncProvider,
  ManagePage,
  openManagePage,
  openVaultButton,
  openVaultPage,
  pressIfReady,
} from './workspace-navigation'
import {
  installGoogleOAuthMock,
  waitForGoogleOAuthSignedIn,
  waitForVaultOperationsIdle,
} from './vault-runtime'

/** The locked hub asks for a vault: a hint over the identity cards, or the
 * plain vault list when no identity card lists the vaults. */
export function vaultChoice(page: Page) {
  return page
    .locator(
      '[data-testid="login-choose-vault-hint"], [data-testid="login-vault-picker"]',
    )
    .first()
}

/** A vault row to unlock: on an identity card, or in the plain vault list. */
export function vaultChoiceOption(page: Page, storeId?: string) {
  const selector = storeId
    ? `[data-testid="identity-vault-row"][data-store-id="${storeId}"], [data-testid="login-vault-option"][data-store-id="${storeId}"]`
    : '[data-testid="identity-vault-row"][data-state="available"], [data-testid="login-vault-option"]'
  return page.locator(selector).first()
}

export type DeviceProtectionAuthorizationObservation = {
  readonly overlayVisible: boolean
  readonly unlockReady: boolean
  readonly pickerVisible: boolean
  readonly authorizeReady: boolean
  readonly vaultAuthenticated: boolean
  readonly workspaceUnlocked: boolean
}

export enum DeviceProtectionAuthorizationGateState {
  Overlay = 'overlay',
  Unlock = 'unlock',
  Picker = 'picker',
  Authorize = 'authorize',
  Unlocked = 'unlocked',
  Open = 'open',
  Waiting = 'waiting',
  Error = 'error',
}

export type DeviceProtectionPostUnlockObservation = {
  readonly loginGateVisible: boolean
  readonly authenticatedShellVisible: boolean
  readonly vaultAuthenticated: boolean
  readonly overlayVisible: boolean
  readonly authorizeReady: boolean
  readonly unlockReady: boolean
  readonly pickerVisible: boolean
  readonly errorVisible: boolean
  /** The vault panel offers to open the unlocked vault. */
  readonly openReady: boolean
}

export function deviceProtectionAuthenticatedSurface(
  workspaceUnlocked: boolean,
  vaultAuthenticated: boolean,
  consentVisible: boolean,
): boolean {
  return workspaceUnlocked || (vaultAuthenticated && consentVisible)
}

export class DeviceProtectionPostUnlockGate {
  constructor(
    private readonly observation: DeviceProtectionPostUnlockObservation,
  ) {}

  state(): DeviceProtectionAuthorizationGateState {
    // Unlocking beside the card keeps the hub up until the vault is opened.
    if (this.observation.openReady) {
      return DeviceProtectionAuthorizationGateState.Open
    }
    if (this.observation.vaultAuthenticated) {
      return DeviceProtectionAuthorizationGateState.Unlocked
    }
    if (
      new AuthenticatedWorkspaceObservation({
        authenticatedShellVisible: this.observation.authenticatedShellVisible,
        loginGateVisible: this.observation.loginGateVisible,
      }).state() === AuthenticatedWorkspaceState.Unlocked
    ) {
      return DeviceProtectionAuthorizationGateState.Unlocked
    }
    if (this.observation.errorVisible) {
      return DeviceProtectionAuthorizationGateState.Error
    }
    if (this.observation.authorizeReady) {
      return DeviceProtectionAuthorizationGateState.Authorize
    }
    return DeviceProtectionAuthorizationGateState.Waiting
  }
}

export function deviceProtectionAuthorizationGateState({
  overlayVisible,
  unlockReady,
  pickerVisible,
  authorizeReady,
  vaultAuthenticated,
  workspaceUnlocked,
}: DeviceProtectionAuthorizationObservation): DeviceProtectionAuthorizationGateState {
  if (vaultAuthenticated || workspaceUnlocked) {
    return DeviceProtectionAuthorizationGateState.Unlocked
  }
  if (overlayVisible) return DeviceProtectionAuthorizationGateState.Overlay
  if (unlockReady) return DeviceProtectionAuthorizationGateState.Unlock
  if (pickerVisible) return DeviceProtectionAuthorizationGateState.Picker
  if (authorizeReady) return DeviceProtectionAuthorizationGateState.Authorize
  return DeviceProtectionAuthorizationGateState.Waiting
}

/** Open the sync providers page (the admin surface that owns providers). */
export async function openStorageSettings(page: Page) {
  await keepVaultIdleLockDisabled(page)
  await assertVaultReady(page)
  await waitForVaultOperationsIdle(page)
  await expect
    .poll(
      async () => {
        try {
          await openManagePage(page, ManagePage.Sync)
          return await page.getByTestId('vault-admin-panel').isVisible()
        } catch {
          return false
        }
      },
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    .toBe(true)
  await expect(page.getByTestId('vault-panel')).not.toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
}

type FirstCloudSync = {
  readonly page: Page
  readonly type: StorageProvider['provider']['type']
}

async function waitForFirstCloudSync({ page, type }: FirstCloudSync) {
  await expect
    .poll(
      () =>
        page.evaluate(
          (kind) =>
            window.__nookVault?.syncProviders.some(
              (row) =>
                row.provider.type === kind &&
                row.syncCheckpoint.state === 'synced',
            ),
          type,
        ),
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    .toBe(true)
}

/** Add and connect a GitHub sync provider from vault settings (vault must be unlocked). */
export async function connectGithubSyncProviderFromSettings(
  page: Page,
  repoName: string,
  pat = 'ghp_test_token',
) {
  await openStorageSettings(page)
  await expandSettingsSection(page, 'storage')
  await beginAddSyncProvider(page)
  await page.getByTestId('provider-option-github').click()
  await expect(page.getByTestId('github-token-setup')).toBeVisible({
    timeout: UI_TIMEOUT_MS,
  })
  await page.getByTestId('github-repo-input').fill(repoName)
  await page.getByTestId('github-pat-input').fill(pat)
  await page.getByTestId('connect-provider-btn').click()
  const connection: FirstCloudSync = { page, type: 'github' }
  await waitForFirstCloudSync(connection)
}

export const SETTINGS_SECTION_TEST_IDS = {
  storage: 'storage-providers-section',
  import: 'vault-import-export-section',
  devices: 'vault-devices-section',
} as const

export type SettingsSection = keyof typeof SETTINGS_SECTION_TEST_IDS

const SETTINGS_SECTION_PAGES: Record<SettingsSection, ManagePage> = {
  storage: ManagePage.Sync,
  import: ManagePage.Import,
  devices: ManagePage.Devices,
}

/** Open the management page that owns one former settings section. */
export async function expandSettingsSection(
  page: Page,
  section: SettingsSection,
) {
  await openManagePage(page, SETTINGS_SECTION_PAGES[section])
  await expect(
    page.getByTestId(SETTINGS_SECTION_TEST_IDS[section]),
  ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
}

/** After reload, authorize the stored vault and enter its secret list. An
 * unlocked workspace can resume on the guide beside the open vault's card. */
export async function reconnectSyncVault(page: Page): Promise<void> {
  await keepVaultIdleLockDisabled(page)
  const gate = page.getByTestId('login-gate')
  await expect(
    gate.or(openedWorkspace(page)).filter({ visible: true }).first(),
  ).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await unlockVaultOnLogin(page)
  await openVaultPage(page)
}

/** Add and connect a local sync provider from vault settings (vault must be unlocked). */
export async function connectGoogleDriveSyncProviderFromSettings(
  page: Page,
  accessToken = E2E_OAUTH_ONBOARD_PROVIDER.accessToken,
) {
  await installGoogleOAuthMock(page, accessToken)
  await openStorageSettings(page)
  await expandSettingsSection(page, 'storage')
  await beginAddSyncProvider(page)
  await page.getByTestId('provider-option-oauth-file').click()
  await expect(page.getByTestId('google-oauth-setup')).toBeVisible({
    timeout: UI_TIMEOUT_MS,
  })
  await page.getByTestId('google-sign-in-btn').click()
  await waitForGoogleOAuthSignedIn(page)
  // Connect & sync opens or creates the account's one Nook root folder.
  await page.getByTestId('connect-provider-btn').click()
  const connection: FirstCloudSync = { page, type: 'oauth-file' }
  await waitForFirstCloudSync(connection)
}

/** An open vault session shows the vault shell, the hub, an identity page,
 * or the add-device flow. */
export async function assertVaultReady(page: Page) {
  await expect(
    page
      .getByTestId('authenticated-shell')
      .or(page.getByTestId('identity-page'))
      .or(page.getByTestId('add-device-page'))
      .or(page.getByTestId('identities-workspace'))
      .or(page.getByTestId('setup-workspace'))
      .first(),
  ).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
}

export async function revealSecretInRow(
  row: import('@playwright/test').Locator,
) {
  const toggle = row.getByTestId('secret-row-toggle')
  if ((await toggle.getAttribute('aria-expanded')) !== 'true') {
    await toggle.click()
  }
  const revealButton = row.getByTestId('reveal-secret-btn')
  await expect(revealButton).toBeVisible({ timeout: UI_TIMEOUT_MS })
  if ((await revealButton.getAttribute('aria-pressed')) !== 'true') {
    // Reveal waits while the page saves or syncs the secret.
    await expect(revealButton).toBeEnabled({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await revealButton.click()
  }
  // The pressed state follows the actual vault decryption, which can queue behind sync.
  await expect(revealButton).toHaveAttribute('aria-pressed', 'true', {
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
}

/** Observe whether a vault row can be clicked to unlock, in one browser turn. */
function vaultRowReady(storeId: string): boolean {
  const selector = storeId
    ? `[data-testid="identity-vault-row"][data-store-id="${storeId}"], [data-testid="login-vault-option"][data-store-id="${storeId}"]`
    : '[data-testid="identity-vault-row"][data-state="available"], [data-testid="login-vault-option"]'
  const row = document.querySelector(selector)
  if (!(row instanceof HTMLButtonElement)) return false
  return row.getClientRects().length > 0 && !row.disabled
}

/** Navigation completes before WASM and the persisted identity finish loading. */
export async function waitForVaultInitialized(page: Page) {
  await expect
    .poll(
      () =>
        page.evaluate(() => {
          const vault = window.__nookVault
          return Boolean(vault && !vault.isInitializing)
        }),
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    .toBe(true)
}

/** After a page load the engine starts before any screen; the login gate is
 * then a UI step, bounded like one. */
export async function expectLoginGateAfterLoad(page: Page) {
  await waitForVaultInitialized(page)
  await expect(page.getByTestId('login-gate')).toBeVisible({
    timeout: UI_TIMEOUT_MS,
  })
}

/**
 * Authorize the wrapped device identity after an explicit or idle lock.
 * A locked hub unlocks from a vault row: the identity's passkey, then the
 * vault opens. An in-workspace authorization prompt is answered directly.
 */
export async function authorizeDeviceProtection(
  page: Page,
  opts?: { storeId?: string },
) {
  await waitForVaultInitialized(page)
  await keepVaultIdleLockDisabled(page)
  const storeId = ((...[v = '']) => v)(opts?.storeId)
  const overlay = page.getByTestId('passkey-auth-overlay')
  const loginGate = page.getByTestId('login-gate')
  const vaultPicker = vaultChoice(page)
  const button = page.getByTestId('device-protection-unlock-btn')

  const isAuthenticatedWorkspace = async () => {
    // Read both surfaces in one browser turn. Separate locator calls can
    // straddle Svelte's access-gate transition and observe a mixed frame
    // (shell from the new state, gate from the old state) indefinitely under
    // a busy worker.
    const probe = await page.evaluate(() => {
      // The vault shell, or an identity page or the add-device flow, which
      // open outside it.
      const shell = document.querySelector(
        '[data-testid="authenticated-shell"], [data-testid="identity-page"], [data-testid="add-device-page"]',
      )
      const gate = document.querySelector('[data-testid="login-gate"]')
      return {
        visibility: {
          authenticatedShellVisible: Boolean(
            shell && shell.getClientRects().length > 0,
          ),
          loginGateVisible: Boolean(gate && gate.getClientRects().length > 0),
        } satisfies AuthenticatedWorkspaceVisibility,
      }
    })
    return (
      new AuthenticatedWorkspaceObservation(probe.visibility).state() ===
      AuthenticatedWorkspaceState.Unlocked
    )
  }

  const authorizeButtonReady = async () => {
    return page.evaluate(
      deviceProtectionButtonReady,
      'device-protection-unlock-btn',
    )
  }

  const authorizationGateState = async () => {
    const observation: DeviceProtectionAuthorizationObservation = {
      overlayVisible: await overlay.isVisible(),
      unlockReady: await page.evaluate(vaultRowReady, storeId),
      pickerVisible: await vaultPicker.isVisible(),
      authorizeReady: await authorizeButtonReady(),
      vaultAuthenticated: await page.evaluate(() =>
        Boolean(window.__nookVault?.isAuthenticated),
      ),
      workspaceUnlocked: await isAuthenticatedWorkspace(),
    }
    return deviceProtectionAuthorizationGateState(observation)
  }

  const authenticatedSurface = async () =>
    deviceProtectionAuthenticatedSurface(
      await isAuthenticatedWorkspace(),
      await page.evaluate(() => Boolean(window.__nookVault?.isAuthenticated)),
      await page.getByTestId('approve-extension-device-btn').isVisible(),
    )

  // Wait for a vault row, an authorization prompt, or true auth.
  await expect
    .poll(
      async () => {
        return authorizationGateState()
      },
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    .not.toBe('waiting')

  const initialState = await authorizationGateState()
  if (initialState === DeviceProtectionAuthorizationGateState.Unlocked) {
    await waitForVaultOperationsIdle(page)
    return
  }

  if (initialState === DeviceProtectionAuthorizationGateState.Authorize) {
    await button.click()
    await expect(loginGate).toBeHidden({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect
      .poll(authenticatedSurface, { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
      .toBe(true)
    await waitForVaultOperationsIdle(page)
    return
  }

  if (!(await overlay.isVisible())) {
    await openVaultPanelAndUnlock(page, storeId)
  }
  let lastPostUnlockObservationText = 'unavailable'
  let firstVisibleVaultError = ''
  const open = openVaultButton(page)
  const postUnlockDeadline = Date.now() + ENROLLMENT_UNLOCK_TIMEOUT_MS
  const observePostUnlock = async () => {
    const surface = await page.evaluate(() => {
      const isVisible = (testId: string) => {
        const element = document.querySelector(`[data-testid="${testId}"]`)
        if (!(element instanceof HTMLElement)) return false
        return (
          element.getClientRects().length > 0 &&
          window.getComputedStyle(element).visibility !== 'hidden'
        )
      }
      const isEnabled = (testId: string) => {
        const element = document.querySelector(`[data-testid="${testId}"]`)
        if (!(element instanceof HTMLButtonElement)) return false
        return (
          isVisible(testId) &&
          !element.disabled &&
          element.getAttribute('aria-disabled') !== 'true'
        )
      }
      const visibleVaultError = document.querySelector(
        '[data-testid="vault-error"]',
      )
      return {
        loginGateVisible: isVisible('login-gate'),
        authenticatedShellVisible:
          isVisible('authenticated-shell') ||
          isVisible('identity-page') ||
          isVisible('add-device-page'),
        vaultAuthenticated: window.__nookVault?.isAuthenticated === true,
        overlayVisible: isVisible('passkey-auth-overlay'),
        authorizeReady: isEnabled('device-protection-unlock-btn'),
        unlockReady: isEnabled('identity-vault-row'),
        pickerVisible:
          isVisible('login-vault-picker') ||
          isVisible('login-choose-vault-hint'),
        errorVisible: isVisible('vault-error'),
        errorText:
          visibleVaultError instanceof HTMLElement && isVisible('vault-error')
            ? visibleVaultError.innerText.trim()
            : '',
      }
    })
    const observation = { ...surface, openReady: await open.isVisible() }
    lastPostUnlockObservationText = JSON.stringify(observation)
    const state = new DeviceProtectionPostUnlockGate(observation).state()
    if (state === DeviceProtectionAuthorizationGateState.Error) {
      firstVisibleVaultError = observation.errorText
    }
    return state
  }
  const postUnlock = { state: DeviceProtectionAuthorizationGateState.Waiting }
  try {
    // Answer the prompts as they come: authorize this device's key, then
    // open the vault the panel offers once it is unlocked.
    let authorized = false
    await expect
      .poll(
        async () => {
          postUnlock.state = await observePostUnlock()
          if (
            postUnlock.state === DeviceProtectionAuthorizationGateState.Open
          ) {
            await pressIfReady(open)
            return false
          }
          if (
            postUnlock.state ===
              DeviceProtectionAuthorizationGateState.Authorize &&
            !authorized
          ) {
            authorized = true
            await button.click()
            return false
          }
          return [
            DeviceProtectionAuthorizationGateState.Unlocked,
            DeviceProtectionAuthorizationGateState.Error,
          ].includes(postUnlock.state)
        },
        { timeout: Math.max(1, postUnlockDeadline - Date.now()) },
      )
      .toBe(true)
    if (postUnlock.state === DeviceProtectionAuthorizationGateState.Error) {
      throw new Error(`Vault authorization failed: ${firstVisibleVaultError}`)
    }
  } catch (failure) {
    throw new Error(
      `Vault authorization did not settle. First visible vault error: ${firstVisibleVaultError}. Last observed gate state: ${lastPostUnlockObservationText}`,
      { cause: failure },
    )
  }
  // Unlocked beside the card, the vault opens from its panel.
  await openUnlockedVault(page)
  await expect(loginGate).toBeHidden({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await expect
    .poll(authenticatedSurface, { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    .toBe(true)
  await waitForVaultOperationsIdle(page)
}

export async function invokeInitializedVaultProviderReload(page: Page) {
  await page.evaluate(async () => {
    enum VaultProviderReloadAvailabilityKind {
      Available = 'available',
      Unavailable = 'unavailable',
    }

    interface AvailableVaultProviderReload {
      readonly kind: VaultProviderReloadAvailabilityKind.Available
      readonly vault: NonNullable<Window['__nookVault']>
    }

    interface UnavailableVaultProviderReload {
      readonly kind: VaultProviderReloadAvailabilityKind.Unavailable
    }

    type VaultProviderReloadAvailability =
      AvailableVaultProviderReload | UnavailableVaultProviderReload

    const availability: VaultProviderReloadAvailability = window.__nookVault
      ? {
          kind: VaultProviderReloadAvailabilityKind.Available,
          vault: window.__nookVault,
        }
      : { kind: VaultProviderReloadAvailabilityKind.Unavailable }
    if (availability.kind === VaultProviderReloadAvailabilityKind.Unavailable) {
      throw new Error('Initialized vault provider reload is unavailable')
    }
    const options: ProviderLoadOptions = { ensureLocalRow: false }
    await availability.vault.loadProviders(options)
  })
}

export /** Wait until the login gate offers a vault to unlock or the vault is already open. */
async function ensureLoginLocalUnlockReady(page: Page) {
  const vaultPanel = page.getByTestId('vault-panel')
  const opened = openedWorkspace(page)
  if (await opened.isVisible()) {
    return
  }

  // A reload can unlock on its own and return to the page it left.
  await expect(page.getByTestId('login-gate').or(opened).first()).toBeVisible({
    timeout: UI_TIMEOUT_MS,
  })
  if (await opened.isVisible()) {
    return
  }

  const vaultRow = vaultChoiceOption(page)

  await expect
    .poll(
      async () => {
        if (await vaultPanel.isVisible()) return 'ready'
        if (await vaultRow.isVisible()) return 'ready'
        await page.evaluate(async () => {
          const vault = window.__nookVault
          await vault?.refreshLocalVaultCatalog?.()
          await vault?.prepareLocalLogin?.()
        })
        return 'waiting'
      },
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    .toBe('ready')
}

/** Unlock from the login gate with the vault row (this device's passkey). */
export async function unlockVaultOnLogin(
  page: Page,
  opts?: { storeId?: string },
) {
  const opened = openedWorkspace(page)
  if (await opened.isVisible()) {
    return
  }
  await ensureLoginLocalUnlockReady(page)
  if (await opened.isVisible()) {
    return
  }
  await openVaultPanelAndUnlock(page, opts?.storeId)
  await openUnlockedVault(page)
}

/** The open vault, or the workspace page an unlock returned to. */
function openedWorkspace(page: Page) {
  return page
    .getByTestId('vault-panel')
    .or(page.getByTestId('authenticated-shell'))
    .first()
}

/** Mark the browser session as explicitly locked so auto-unlock stays off after reload. */
export async function disableLoginAutoUnlock(page: Page) {
  await page.evaluate(() => {
    sessionStorage.setItem('nook_vault_session_locked', '1')
  })
}

/** @deprecated `disableLoginAutoUnlock` no longer adds a dummy provider. */
export async function removeE2eDummyGithubSyncProvider(page: Page) {
  await page.evaluate(() => {})
}

export enum VaultPanelUnlockProgress {
  Waiting = 'waiting',
  Requested = 'requested',
  Continued = 'continued',
}

/** Open a vault's panel beside its card and unlock it with this device's
 * key. The plain vault list unlocks on the row itself. */
export async function openVaultPanelAndUnlock(page: Page, storeId = '') {
  const unlock = page.getByTestId('vault-panel-unlock')
  const open = openVaultButton(page)
  const shell = page.getByTestId('authenticated-shell')
  const row = vaultChoiceOption(page, storeId)
  const overlay = page.getByTestId('passkey-auth-overlay')
  const closedRow = row.and(page.locator(':not([aria-expanded="true"])'))
  // On the extension-connect route an opened vault goes straight to consent.
  const consent = page.getByTestId('extension-connect-consent')
  // A PIN-protected browser asks for its PIN on the card instead; that prompt
  // replaces the panel's unlock, so it is the unlock continuing too.
  const cardPin = page.getByTestId('card-pin-input')
  // Automatic unlock may replace a disabled row or panel between observations.
  // Re-read the current state instead of waiting for a retired control.
  await expect
    .poll(
      async () => {
        switch (
          await shell
            .or(open)
            .or(overlay)
            .or(consent)
            .or(cardPin)
            .first()
            .isVisible()
        ) {
          case true:
            return VaultPanelUnlockProgress.Continued
          case false:
            break
        }
        switch (await pressIfReady(unlock)) {
          case true:
            return VaultPanelUnlockProgress.Requested
          case false:
            break
        }
        await pressIfReady(closedRow)
        return VaultPanelUnlockProgress.Waiting
      },
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    .not.toBe(VaultPanelUnlockProgress.Waiting)
}

/** The protected setup page exposes one way to unlock and no vault identities. */
export async function expectSetupLocked(page: Page) {
  const gate = page.getByTestId('setup-locked-device')
  await expect(gate).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await expect(page).toHaveURL(/\/setup$/)
  await expect(gate.getByRole('heading', { level: 1 })).toHaveAccessibleName(
    'Unlock this device',
  )
  await expect(gate.getByRole('button')).toHaveCount(1)
  const unlock = gate.getByTestId('setup-unlock-device')
  await expect(unlock).toHaveAccessibleName('Unlock')
  await expect(unlock).toBeEnabled()
  await expect(page.getByTestId('identity-card')).toHaveCount(0)
  await expect(page.getByTestId('identities-hub')).toHaveCount(0)
  await expect(page.getByTestId('setup-guide')).toHaveCount(0)
  return unlock
}

/** Reopen guided setup directly, including when the browser already unlocked it. */
export async function unlockSetupWorkspace(page: Page) {
  const unlock = page.getByTestId('setup-unlock-device')
  const workspace = page.getByTestId('setup-workspace')
  await expect
    .poll(
      async () => (await workspace.isVisible()) || (await pressIfReady(unlock)),
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    .toBe(true)
  await expect(workspace).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
}

/** After an unlock beside the card, go into the vault the panel offers,
 * pressing Unlock again while it is still offered. */
export async function openUnlockedVault(page: Page) {
  // The vault, or the page the unlock returns to: a workspace page, an
  // identity page, adding a device, or approving an extension.
  const workspace = page
    .getByTestId('vault-panel')
    .or(page.getByTestId('authenticated-shell'))
    .or(page.getByTestId('identity-page'))
    .or(page.getByTestId('add-device-page'))
    .or(page.getByTestId('approve-extension-device-btn'))
    .first()
  const open = openVaultButton(page)
  const unlock = page.getByTestId('vault-panel-unlock')
  await expect
    .poll(
      async () => {
        if (await workspace.isVisible()) return 'open'
        if (!(await pressIfReady(unlock))) await pressIfReady(open)
        return 'waiting'
      },
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    .not.toBe('waiting')
}
