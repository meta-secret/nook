import { Effect } from 'effect'
import { measureWordPin, readWordPin, WordPinAction } from './helpers/word-pin'
import { ok } from 'node:assert/strict'
import type { Browser, BrowserContext, Page } from '@playwright/test'
import { expect, test } from './fixtures'
import { en as enLocale } from '../tests/fixtures/locales'
import {
  addSecret,
  createIsolatedContext,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  expectFirstVaultOpen,
  expectLoginGateAfterLoad,
  openStoreId,
  waitForVaultAppMount,
  parseJson,
  SENTINEL_APP,
  requireRecord,
  readStringProperty,
  revealSecretValue,
  revealDeviceProtectionCreateWorkflow,
  signedSentinelInvitation,
  waitForPersistedAppLog,
  openVaultPage,
  openVaultPanelAndUnlock,
  startFirstRun,
  unlockVaultOnLogin,
  openVaultRow,
} from './helpers'

declare global {
  interface Window {
    __nookE2eReleaseStorage?: () => void
  }
}

async function clickDeviceProtectionSetup(page: Page) {
  await revealDeviceProtectionCreateWorkflow(page)
  const setupButton = page.getByTestId('device-protection-setup-btn')
  const wait: { timeout: number } = { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS }
  await expect(setupButton).toBeVisible(wait)
  await expect(setupButton).toBeEnabled(wait)
  await setupButton.click(wait)
}

async function createSentinelParticipantResponse(
  browser: Browser,
  invitationLink: string,
  localAppUrl: string,
  label: string,
): Promise<{ context: BrowserContext; responseLink: string }> {
  const context = await createIsolatedContext(browser)
  await context.addInitScript(() => {
    if (location.protocol === 'http:' || location.protocol === 'https:')
      localStorage.setItem('nook_e2e_manual_passkey', 'true')
  })
  const participant = await context.newPage()
  const invitation = new URL(invitationLink)
  const participantUrl = new URL(
    `${invitation.pathname}${invitation.search}${invitation.hash}`,
    localAppUrl,
  ).toString()
  await participant.goto(participantUrl)
  await waitForVaultAppMount(participant)
  await expect(
    participant.getByTestId('sentinel-genesis-participant-step'),
  ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await participant.getByTestId('sentinel-genesis-connect-device').click()
  await expect(participant.getByTestId('passkey-auth-overlay')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await revealDeviceProtectionCreateWorkflow(participant)
  const labelInput = participant.getByTestId('device-protection-label-input')
  await labelInput.fill(label)
  await clickDeviceProtectionSetup(participant)
  const responseOutput = participant.getByTestId(
    'sentinel-genesis-generated-response',
  )
  await expect(responseOutput).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  const responseLink = await responseOutput.inputValue()
  expect(responseLink).toContain('#sentinel-response=')
  expect(responseLink).not.toContain('publicKeyAnnouncement')
  return { context, responseLink }
}

async function unlockExistingVaultWithPasskey(page: Page) {
  await expect(page.getByTestId('passkey-auth-overlay')).toBeHidden()
  const unlockVaultButton = page.getByTestId('keyring-vault-row').first()
  await expect(unlockVaultButton).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await unlockVaultOnLogin(page)
  await expect(page.getByTestId('vault-panel')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await expect(page.getByTestId('passkey-auth-overlay')).toHaveCount(0)
}

async function openFirstRunProtection(page: Page) {
  await expect(page.getByTestId('first-vault-start')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await startFirstRun(page)
  await expect(page.getByTestId('first-run-protect-step')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await expect(page.getByTestId('device-protection-gate')).toBeVisible()
}

interface RequiredVaultStringInput {
  page: Page
  key: string
}

interface LocalKeyStoreEntrySnapshot {
  keyringId: string
  appId: string
  wrappedAppKey: {
    protection: string
    ciphertext?: string
  }
}

enum KeyringDirectorySelectionKind {
  Empty = 'empty',
  Selected = 'selected',
}

async function readRequiredVaultString({
  page,
  key,
}: RequiredVaultStringInput): Promise<string> {
  return page.evaluate(
    (valueKey) =>
      new Promise<string>((resolve, reject) => {
        const request = indexedDB.open('nook_db')
        request.onerror = () => reject(request.error)
        request.onsuccess = () => {
          const db = request.result
          const transaction = db.transaction('vault', 'readonly')
          const store = transaction.objectStore('vault')
          const valueRequest = store.get(valueKey)
          transaction.onerror = () => reject(transaction.error)
          transaction.oncomplete = () => {
            db.close()
            if (typeof valueRequest.result !== 'string') {
              reject(new Error(`Required vault value is missing: ${valueKey}`))
              return
            }
            resolve(valueRequest.result)
          }
        }
      }),
    key,
  )
}

async function readActiveLocalKeyStoreEntry(
  page: Page,
): Promise<LocalKeyStoreEntrySnapshot> {
  const rawDirectory = await readRequiredVaultString({
    page,
    key: 'identity_directory_v1',
  })
  const rawKeyStore = await readRequiredVaultString({
    page,
    key: 'local_identity_keyring_v1',
  })
  const directoryRecord = requireRecord(
    parseJson(rawDirectory),
    'keyring directory',
  )
  const selectionRecord = requireRecord(
    directoryRecord.selection,
    'keyring directory selection',
  )
  const kind = readStringProperty(
    selectionRecord,
    'kind',
    'keyring directory selection',
  )
  if (
    kind !== KeyringDirectorySelectionKind.Empty &&
    kind !== KeyringDirectorySelectionKind.Selected
  ) {
    throw new Error(`Unknown keyring directory selection kind: ${kind}`)
  }
  if (kind === KeyringDirectorySelectionKind.Empty)
    throw new Error('No local key store entry is selected.')
  const selectedKeyringId = readStringProperty(
    selectionRecord,
    'identityId',
    'keyring directory selection',
  )

  const keyStoreRecord = requireRecord(
    parseJson(rawKeyStore),
    'local key store',
  )
  expect(keyStoreRecord.version).toBe('V2')
  const keyStoreData = requireRecord(
    keyStoreRecord.data,
    'local key store data',
  )
  const entriesValue = keyStoreData.entries
  if (!Array.isArray(entriesValue)) {
    throw new Error('Local key store entries were not an array.')
  }
  const entries: LocalKeyStoreEntrySnapshot[] = []
  for (const entryValue of entriesValue) {
    const entryRecord = requireRecord(entryValue, 'local key store entry')
    const label = 'local key store wrapped app key'
    const wrapped = requireRecord(entryRecord.wrappedAppKey, label)
    ok(wrapped.version === 'V2', 'Expected wrapped app key V2')
    const wrappedRecord = requireRecord(wrapped.data, label)
    const protection = readStringProperty(wrappedRecord, 'protection', label)
    const wrappedAppKey =
      'ciphertext' in wrappedRecord
        ? {
            protection,
            ciphertext: readStringProperty(wrappedRecord, 'ciphertext', label),
          }
        : { protection }
    entries.push({
      keyringId: readStringProperty(
        entryRecord,
        'identityId',
        'local key store entry',
      ),
      appId: readStringProperty(entryRecord, 'appId', 'local key store entry'),
      wrappedAppKey,
    })
  }
  const entry = entries.find(
    (candidate) => candidate.keyringId === selectedKeyringId,
  )
  if (!entry) {
    throw new Error(
      `Selected local key store entry is missing: ${selectedKeyringId}`,
    )
  }
  return entry
}

async function readPersistedDeviceIdentity(page: Page): Promise<string> {
  const entry = await readActiveLocalKeyStoreEntry(page)
  return JSON.stringify(entry.wrappedAppKey)
}

async function readDeviceId(page: Page): Promise<string> {
  const entry = await readActiveLocalKeyStoreEntry(page)
  return entry.appId
}

async function clearProtectedAppKeyMetadata(page: Page): Promise<void> {
  await page.evaluate(
    () =>
      new Promise<void>((resolve, reject) => {
        const request = indexedDB.open('nook_db')
        request.onerror = () => reject(request.error)
        request.onsuccess = () => {
          const db = request.result
          const transaction = db.transaction('vault', 'readwrite')
          const store = transaction.objectStore('vault')
          store.delete('local_identity_keyring_v1')
          transaction.onerror = () => reject(transaction.error)
          transaction.oncomplete = () => {
            db.close()
            resolve()
          }
        }
      }),
  )
}

test.describe('passkey device-key protection', () => {
  test('offers passkey creation first and lets a new device inspect options without enrolling', async ({
    page,
  }) => {
    await page.goto('/app/')
    await expectLoginGateAfterLoad(page)
    await expect(page.getByTestId('device-protection-gate')).toHaveCount(0)
    await openFirstRunProtection(page)
    const dock = page.getByTestId('first-run-protect-step')
    await expect(
      dock.getByRole('heading', { name: 'Protect your vault' }),
    ).toBeFocused()
    const back = page
      .getByTestId('setup-navigation')
      .getByTestId('first-run-back')
    const existing = dock.getByRole('button', {
      name: 'Use existing passkey',
      exact: true,
    })
    const create = dock.getByRole('button', {
      name: 'Create new passkey',
      exact: true,
    })
    const options = dock.getByTestId('device-protection-options-toggle')
    await page.keyboard.press('Shift+Tab')
    await expect(back).toBeFocused()
    await page.keyboard.press('Tab')
    await expect(create).toBeFocused()
    await page.keyboard.press('Tab')
    await expect(options).toBeFocused()
    await page.keyboard.press('Tab')
    await expect(existing).toBeFocused()
    await expect(dock.getByTestId('mode-group-device')).toBeHidden()
    await options.press('Enter')
    await expect(dock.getByRole('radio', { checked: true })).toBeVisible()
    await expect(existing).toBeEnabled()
    await options.press('Enter')
    await expect(dock.getByTestId('mode-group-device')).toBeHidden()
    await back.press('Enter')
    await expect(page.getByTestId('first-run-create-keyring-btn')).toBeFocused()
    await expect(page.getByTestId('first-run-extension-step')).toHaveCount(0)
  })

  test(
    'uses participant passkeys and adds invitation-bound responses from the pre-genesis card',
    SENTINEL_APP,
    async ({ browser, page }) => {
      await page.addInitScript(() => {
        localStorage.setItem('nook_e2e_manual_passkey', 'true')
      })
      await page.goto('/')
      await waitForVaultAppMount(page)

      await page.getByTestId('get-started-path-sentinel').click()
      await page.getByTestId('sentinel-dashboard-card-stack').click()
      await expect(
        page.getByTestId('sentinel-onboarding-keyring'),
      ).toBeVisible()
      await expect(
        page.getByTestId('sentinel-genesis-policy-step'),
      ).toHaveCount(0)
      await expect(page.getByTestId('passkey-auth-overlay')).toHaveCount(0)
      await expect(
        page.getByTestId('sentinel-genesis-response-input'),
      ).toHaveCount(0)
      await page.getByTestId('sentinel-onboarding-create-keys').click()
      await expect(page.getByTestId('passkey-auth-overlay')).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      await expect(
        page.getByTestId('sentinel-genesis-response-input'),
      ).toHaveCount(0)
      await clickDeviceProtectionSetup(page)
      await expect(page.getByTestId('sentinel-genesis-name-step')).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      await expect(
        page.getByTestId('sentinel-genesis-response-input'),
      ).toHaveCount(0)
      await expect(
        page.getByTestId('sentinel-card-stack-dashboard'),
      ).toContainText('AUTOMATICALLY INCLUDED')
      await page
        .getByTestId('sentinel-genesis-name-input')
        .fill('Passkey Sentinel')
      await page.getByTestId('sentinel-onboarding-continue-policy').click()
      await expect(
        page.getByTestId('sentinel-genesis-policy-step'),
      ).toBeVisible()
      await page.getByTestId('sentinel-genesis-participant-count').click()
      await page.getByTestId('sentinel-participant-count-option-3').click()
      await page.getByTestId('sentinel-onboarding-continue-devices').click()
      await expect(
        page.getByTestId('sentinel-genesis-response-input'),
      ).toBeVisible()
      await expect(
        page.getByTestId('sentinel-genesis-authentication-instructions'),
      ).toContainText('Paste the signed response')
      const invitationLink = await page
        .getByTestId('sentinel-genesis-request-output')
        .inputValue()
      expect(invitationLink).toContain('/vault#sentinel-request=')
      expect(invitationLink).toContain('#sentinel-request=')

      const participantNameInput = page.getByTestId(
        'sentinel-genesis-participant-name',
      )
      await expect(participantNameInput).toBeVisible()
      await expect(
        page.getByTestId('sentinel-genesis-add-participant'),
      ).toBeDisabled()
      await participantNameInput.fill("Ada's iPhone")
      await expect(
        page.getByTestId('sentinel-genesis-add-participant'),
      ).toBeDisabled()

      const participantOne = await createSentinelParticipantResponse(
        browser,
        invitationLink,
        page.url(),
        'Sentinel participant one',
      )
      await page
        .getByTestId('sentinel-genesis-response-input')
        .fill(participantOne.responseLink)
      await expect(
        page.getByTestId('sentinel-genesis-authentication-ready'),
      ).toContainText('Authentication response received')
      await participantNameInput.fill("Ada's iPhone")
      await expect(
        page.getByTestId('sentinel-genesis-add-participant'),
      ).toBeEnabled()

      await page.getByTestId('sentinel-genesis-add-participant').click()
      await expect(
        page.getByTestId('sentinel-card-stack-dashboard'),
      ).toContainText("Ada's iPhone")

      const participantTwo = await createSentinelParticipantResponse(
        browser,
        invitationLink,
        page.url(),
        'Sentinel participant two',
      )
      expect(participantTwo.responseLink).toContain('/vault#sentinel-response=')
      const participantResponseUrl = new URL(participantTwo.responseLink)
      const localParticipantResponseUrl = new URL(
        `${participantResponseUrl.pathname}${participantResponseUrl.search}${participantResponseUrl.hash}`,
        new URL(page.url()).origin,
      )
      await page.evaluate((responseLink) => {
        window.location.href = responseLink
      }, localParticipantResponseUrl.href)
      await expect(page).toHaveURL(/\/vault$/)
      await expect(
        page.getByTestId('sentinel-genesis-authentication-ready'),
      ).toContainText('Authentication response received')
      await participantNameInput.fill("Grace's Laptop")
      await page.getByTestId('sentinel-genesis-add-participant').click()
      await expect(
        page.getByTestId('sentinel-card-stack-dashboard'),
      ).toContainText("Grace's Laptop")
      await expect(
        page.getByTestId('sentinel-genesis-participant-fields'),
      ).toHaveCount(0)
      const ceremonyReadinessOptions: { timeout: number } = {
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      }
      await expect(
        page.getByTestId('sentinel-genesis-ceremony-step'),
      ).toBeVisible(ceremonyReadinessOptions)
      await expect(page.getByTestId('sentinel-genesis-progress')).toContainText(
        '3 / 3',
        ceremonyReadinessOptions,
      )
      await expect(page.getByTestId('sentinel-genesis-finalize')).toBeEnabled()
      await expect(
        page.getByTestId('sentinel-onboarding-progress').locator('li').nth(3),
      ).toHaveAttribute('data-current', 'step')
      await page.getByTestId('sentinel-genesis-finalize').click()
      await expect(page.getByTestId('sentinel-genesis-deliveries')).toBeVisible(
        ceremonyReadinessOptions,
      )
      await expect(
        page.getByTestId('sentinel-genesis-ceremony-step'),
      ).toHaveCount(0)
      await expect(page.getByTestId('sentinel-genesis-progress')).toHaveCount(0)
      await expect(page.getByTestId('sentinel-genesis-delivery')).toHaveCount(
        2,
        ceremonyReadinessOptions,
      )

      await participantOne.context.close()
      await participantTwo.context.close()
    },
  )

  test(
    'cancels queued initiator keys when navigation unmounts the access gate',
    SENTINEL_APP,
    async ({ page }) => {
      await page.addInitScript(() => {
        localStorage.setItem('nook_e2e_manual_passkey', 'true')
      })
      await page.goto('/')
      await waitForVaultAppMount(page)
      await queueSentinelInitiatorKeys(page)

      await page.evaluate(() => {
        history.pushState({}, '', '/privacy')
        window.dispatchEvent(new PopStateEvent('popstate'))
      })
      await expect(page.getByTestId('legal-document-page')).toHaveAttribute(
        'data-legal-page',
        'privacy',
      )
      await page.goBack()
      await expect(page).toHaveURL(/\/vault$/)
      await expect(page.getByTestId('passkey-auth-overlay')).toHaveCount(0)
      await expect(page.getByTestId('get-started-path-sentinel')).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })

      await queueSentinelInitiatorKeys(page)
      await page.evaluate(() => {
        history.pushState({}, '', '/help')
        window.dispatchEvent(new PopStateEvent('popstate'))
      })
      await expect(page.getByTestId('help-page')).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      await expect(page.getByTestId('help-navigation-sentinel')).toBeVisible()
      await expect(page.getByTestId('help-navigation-extension')).toHaveCount(0)
      await page.getByTestId('help-close-btn').click()
      await expect(page.getByTestId('passkey-auth-overlay')).toHaveCount(0)
      await expect(page.getByTestId('get-started-path-sentinel')).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })

      await queueSentinelInitiatorKeys(page)
    },
  )

  test('resumes an invitation response after participant protection setup', async ({
    page,
  }) => {
    await page.addInitScript(() => {
      localStorage.setItem('nook_e2e_manual_passkey', 'true')
    })
    const invitation = await signedSentinelInvitation()
    await page.goto('/vault')
    await page.evaluate((request) => {
      history.pushState(
        {},
        '',
        `/vault#sentinel-request=${encodeURIComponent(request)}`,
      )
      window.dispatchEvent(new PopStateEvent('popstate'))
    }, invitation)
    await expect(
      page.getByTestId('sentinel-genesis-participant-step'),
    ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    await page.getByTestId('sentinel-genesis-connect-device').click()
    await expect(page.getByTestId('passkey-auth-overlay')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await page.goBack()
    await expect(page).toHaveURL(/\/vault$/)
    await expect(page.getByTestId('passkey-auth-overlay')).toHaveCount(0)
    await expect(page.getByTestId('sentinel-genesis-connect-card')).toHaveCount(
      0,
    )
    // Leaving the invitation URL returns to the first screen.
    await expect(page.getByTestId('first-vault-start')).toBeVisible()
    await page.evaluate((request) => {
      history.pushState(
        {},
        '',
        `/vault#sentinel-request=${encodeURIComponent(request)}`,
      )
      window.dispatchEvent(new PopStateEvent('popstate'))
    }, invitation)
    await expect(
      page.getByTestId('sentinel-genesis-participant-step'),
    ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    await page.getByTestId('sentinel-genesis-connect-device').click()
    await expect(page.getByTestId('passkey-auth-overlay')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await revealDeviceProtectionCreateWorkflow(page)
    await page
      .getByTestId('device-protection-label-input')
      .fill('Protected invitation participant')
    await clickDeviceProtectionSetup(page)
    const generatedResponse = page.getByTestId(
      'sentinel-genesis-generated-response',
    )
    await expect(generatedResponse).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(generatedResponse).toHaveValue(/#sentinel-response=/)
    await page.getByTestId('sentinel-genesis-finish-invitation').click()
    await expect(
      page.getByTestId('sentinel-genesis-participant-step'),
    ).toHaveCount(0)
    await expect(page.getByTestId('app-shell-content')).not.toBeEmpty()

    await page.evaluate((request) => {
      history.pushState(
        {},
        '',
        `/vault#sentinel-request=${encodeURIComponent(request)}`,
      )
      window.dispatchEvent(new PopStateEvent('popstate'))
    }, invitation)
    await expect(
      page.getByTestId('sentinel-genesis-participant-step'),
    ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    await page.evaluate(() => {
      const vault = window.__nookVault
      if (!vault) throw new Error('Vault runtime is not exposed')
      let releaseStorage: () => void = () => {}
      const blocker = new Promise<void>((resolve) => {
        releaseStorage = resolve
      })
      window.__nookE2eReleaseStorage = releaseStorage
      void vault.enqueueStorage(async () => {
        await blocker
        return vault.admitManager()
      })
    })
    await page.getByTestId('sentinel-genesis-connect-device').click()
    await expect
      .poll(
        () =>
          page.evaluate(() =>
            ((v) => (v ? v : false))(window.__nookVault?.isVerifying),
          ),
        { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
      )
      .toBe(true)
    await page.goBack()
    await expect(page).toHaveURL(/\/vault$/)
    await page.evaluate(() => {
      window.__nookE2eReleaseStorage?.()
      delete window.__nookE2eReleaseStorage
    })
    await expect
      .poll(
        () =>
          page.evaluate(() =>
            ((...[v = true]) => v)(window.__nookVault?.isVerifying),
          ),
        { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
      )
      .toBe(false)
    await expect(
      page.getByTestId('sentinel-genesis-generated-response'),
    ).toHaveCount(0)
    // Participant protection alone must not create a personal keyring.
    await expect(page.getByTestId('first-vault-start')).toBeVisible()
    await expect(page.getByTestId('keyring-card')).toHaveCount(0)
  })

  test('derives the device identity and requires passkey authorization after reload', async ({
    page,
  }) => {
    await page.addInitScript(() => {
      localStorage.setItem('nook_e2e_manual_passkey', 'true')
    })
    await page.goto('/app/')

    await openFirstRunProtection(page)
    await revealDeviceProtectionCreateWorkflow(page)
    await page.getByTestId('device-protection-label-input').fill('Work laptop')
    await clickDeviceProtectionSetup(page)
    await expectFirstVaultOpen(page)
    const deviceId = await readDeviceId(page)
    const shortDeviceId = `${deviceId.slice(0, 6)}...${deviceId.slice(-4)}`
    await expect
      .poll(() =>
        page.evaluate(() => localStorage.getItem('nook_e2e_passkey_label')),
      )
      .toBe(`Work laptop - device ${shortDeviceId}`)

    const wrapped = await readPersistedDeviceIdentity(page)

    expect(wrapped).toContain('"protection":"passkey-derived"')
    expect(wrapped).not.toContain('"ciphertext"')
    expect(wrapped).not.toContain('AGE-SECRET-KEY-')

    await page.getByTestId('header-lock-vault-btn').click()
    await unlockExistingVaultWithPasskey(page)

    await page.reload()
    await unlockExistingVaultWithPasskey(page)
  })

  test('reuses high-security device mode without showing it during vault naming', async ({
    page,
  }) => {
    await page.addInitScript(() => {
      localStorage.setItem('nook_e2e_manual_passkey', 'true')
    })
    await page.goto('/app/')

    await openFirstRunProtection(page)
    await revealDeviceProtectionCreateWorkflow(page)
    const highSecurity = page.getByRole('radio', { name: /^High security\b/ })
    await highSecurity.check()
    await expect(highSecurity).toBeChecked()
    await clickDeviceProtectionSetup(page)
    await expectFirstVaultOpen(page)
    await expect(page.getByTestId('mode-group-device')).toHaveCount(0)

    await page.getByTestId('header-lock-vault-btn').click()
    await unlockExistingVaultWithPasskey(page)
    await expect(page.getByTestId('mode-group-device')).toHaveCount(0)
    expect(await readPersistedDeviceIdentity(page)).toContain(
      '"protection":"passkey-wrapped-local"',
    )
  })

  test('recovers the device key from its passkey when its stored metadata is missing', async ({
    page,
  }) => {
    await page.addInitScript(() => {
      localStorage.setItem('nook_e2e_manual_passkey', 'true')
    })
    await page.goto('/app/')

    await openFirstRunProtection(page)
    await clickDeviceProtectionSetup(page)
    await expectFirstVaultOpen(page)

    const originalDeviceId = await readDeviceId(page)
    const originalStoreId = await openStoreId(page)
    const label = 'Passkey recovery check'
    const value = 'original-vault-value'
    await addSecret(page, label, value)
    await clearProtectedAppKeyMetadata(page)

    await page.reload()
    // Existing vault stays in the app unlock workflow while device recovery is
    // deferred until the user explicitly asks to unlock it.
    await expectLoginGateAfterLoad(page)
    await expect(page.getByTestId('keyring-vault-row').first()).toBeVisible()
    await expect(page.getByTestId('passkey-auth-overlay')).toHaveCount(0)
    await expect(page.getByTestId('keyring-vault-row').first()).toBeEnabled()

    await openVaultPanelAndUnlock(page, originalStoreId)
    await expect(page.getByTestId('passkey-auth-overlay')).toBeVisible()
    await expect(page.getByTestId('passkey-auth-overlay-dismiss')).toBeVisible()
    await page.getByTestId('device-protection-use-existing-choice').click()
    // The passkey derives the same app key again, so the keyring and its
    // vault open as before; no replacement key is made.
    await expect(page.getByTestId('passkey-auth-overlay')).toHaveCount(0, {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(page.getByTestId('device-protection-error')).toHaveCount(0)
    await expect(openVaultRow(page)).toHaveAttribute(
      'data-store-id',
      originalStoreId,
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    await openVaultPage(page)
    expect(await readDeviceId(page)).toBe(originalDeviceId)
    expect(await revealSecretValue(page, label)).toBe(value)
  })

  for (const [action, control] of [
    ['create', 'device-protection-setup-btn'],
    ['recover', 'device-protection-use-existing-choice'],
  ] as const) {
    test(`blocks ${action} when WebAuthn is unavailable`, async ({ page }) => {
      await page.addInitScript(() => {
        localStorage.setItem('nook_e2e_manual_passkey', 'true')
        localStorage.setItem('nook_e2e_passkey_mode', 'unavailable')
      })
      await page.goto('/app/')
      await openFirstRunProtection(page)
      await page.getByTestId(control).click()
      await expect(page.getByTestId('device-protection-error')).toContainText(
        enLocale.device_protection.passkey_unlock_unavailable,
      )
      await expect(page.getByTestId(control)).toBeEnabled()
      await expect(page.locator('input[type="password"]')).toHaveCount(0)
      await expect(page.getByTestId('first-run-extension-step')).toHaveCount(0)
      const filter: Parameters<typeof waitForPersistedAppLog>[1] = {
        scope: 'vault-device-protection',
        level: 'warn',
        messageIncludes: 'passkey ceremony did not complete',
      }
      const entry = await waitForPersistedAppLog(page, filter)
      expect(entry.data).toContain(`"action":"${action}"`)
      expect(entry.data).toContain('"kind":"passkey"')
      expect(entry.data).toContain('"detail":"unavailable"')
    })
  }

  for (const scenario of [
    {
      mode: 'unsupported',
      message: enLocale.device_protection.passkey_unlock_unavailable,
    },
    {
      mode: 'not-supported-error',
      message: /couldn’t finish setting up your passkey/i,
    },
    {
      mode: 'security-error',
      message:
        /Your browser blocked (passkeys at this address|the passkey request)/,
    },
  ]) {
    test(`keeps ${scenario.mode} explicit`, async ({ page }) => {
      await page.addInitScript((mode) => {
        localStorage.setItem('nook_e2e_manual_passkey', 'true')
        localStorage.setItem('nook_e2e_passkey_mode', mode)
      }, scenario.mode)
      await page.goto('/app/')
      await openFirstRunProtection(page)
      await clickDeviceProtectionSetup(page)

      await expect(page.getByTestId('device-protection-error')).toContainText(
        scenario.message,
      )
      await expect(
        page.getByTestId('device-protection-setup-btn'),
      ).toBeEnabled()
      await expect(page.locator('input[type="password"]')).toHaveCount(0)
      await expect(page.getByTestId('first-run-extension-step')).toHaveCount(0)
    })
  }

  test('keeps setup recoverable after passkey cancellation', async ({
    page,
  }) => {
    await page.addInitScript(() => {
      localStorage.setItem('nook_e2e_manual_passkey', 'true')
      localStorage.setItem('nook_e2e_passkey_mode', 'cancel')
    })
    await page.goto('/app/')
    await openFirstRunProtection(page)
    await clickDeviceProtectionSetup(page)

    await expect(page.getByTestId('device-protection-error')).toContainText(
      'This browser did not finish creating the passkey',
    )
    await expect(page.getByTestId('device-protection-setup-btn')).toBeEnabled()
    await expect(page.locator('input[type="password"]')).toHaveCount(0)
  })

  test('authenticates a fresh device with an existing passkey', async ({
    page,
  }) => {
    await page.addInitScript(() => {
      localStorage.setItem('nook_e2e_manual_passkey', 'true')
    })
    await page.goto('/app/')
    await openFirstRunProtection(page)
    await page
      .getByRole('button', { name: 'Use existing passkey', exact: true })
      .click()
    await expect(page.getByTestId('first-run-extension-step')).toBeVisible()
  })

  test('a cancelled authentication leaves enrollment available on the same screen', async ({
    page,
  }) => {
    await page.addInitScript(() => {
      localStorage.setItem('nook_e2e_manual_passkey', 'true')
      localStorage.setItem('nook_e2e_passkey_mode', 'cancel')
    })
    await page.goto('/app/')
    await openFirstRunProtection(page)
    await page.evaluate(() => {
      const create = navigator.credentials.create.bind(navigator.credentials)
      navigator.credentials.create = (...args) => {
        sessionStorage.setItem('e2e-implicit-enrollment', 'called')
        return create(...args)
      }
    })
    const existing = page.getByTestId('device-protection-use-existing-choice')
    await existing.click()
    await expect(page.getByTestId('device-protection-error')).toContainText(
      "Your passkey wasn't used",
    )
    await expect(existing).toBeFocused()
    await expect(page.getByTestId('device-protection-setup-btn')).toBeEnabled()
    await expect(page.getByTestId('first-run-extension-step')).toHaveCount(0)
    await expect(page.locator('input[type="password"]')).toHaveCount(0)
    expect(
      await page.evaluate(
        () => sessionStorage.getItem('e2e-implicit-enrollment') === 'called',
      ),
    ).toBe(false)
    await page.evaluate(() => localStorage.removeItem('nook_e2e_passkey_mode'))
    await page.getByTestId('device-protection-options-toggle').click()
    expect(
      await page.evaluate(
        () => sessionStorage.getItem('e2e-implicit-enrollment') === 'called',
      ),
    ).toBe(false)
    await page.getByTestId('device-protection-setup-btn').click()
    await expect(page.getByTestId('first-run-extension-step')).toBeVisible()
    expect(
      await page.evaluate(
        () => sessionStorage.getItem('e2e-implicit-enrollment') === 'called',
      ),
    ).toBe(true)
  })
})

/** Start Sentinel creation up to the queued initiator-key passkey prompt. */
async function queueSentinelInitiatorKeys(page: Page): Promise<void> {
  await page.getByTestId('get-started-path-sentinel').click()
  await page.getByTestId('sentinel-dashboard-card-stack').click()
  await page.getByTestId('sentinel-onboarding-create-keys').click()
  await expect(page.getByTestId('passkey-auth-overlay')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
}

test.describe('local word PIN', () => {
  test.use({ trace: 'off', screenshot: 'off', video: 'off' })

  test('reopens the same vault with its generated PIN after locking and reloading', async ({
    page,
  }) => {
    test.setTimeout(180_000)
    await Effect.runPromise(
      Effect.tryPromise(async () => {
        await page.goto('/app/')
        await openFirstRunProtection(page)
        const words = page.getByTestId('device-protection-word-pin-words')
        await expect(words).toHaveCount(0)
        await page.getByTestId('device-protection-word-pin-choice').click()
        const pin = await readWordPin(words)
        await page.getByTestId('device-protection-word-pin-continue').click()
        await expect(words).toHaveCount(0)
        const input = page.getByTestId('device-protection-word-pin-input')
        await pin.confirm(input)
        const wait = { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS }
        await measureWordPin(page, WordPinAction.WebSetup, async () => {
          await page.getByTestId('device-protection-word-pin-confirm').click()
          await expect(page.getByTestId('first-run-protect-step')).toBeHidden(
            wait,
          )
        })
        await expectFirstVaultOpen(page)
        const originalStoreId = await openStoreId(page)
        await page.getByTestId('header-lock-vault-btn').click()
        await expect(page.getByTestId('keyring-vault-row').first()).toBeVisible(
          wait,
        )
        await page.reload()
        await openVaultPanelAndUnlock(page, originalStoreId)
        const unlock = page.getByTestId('device-protection-word-pin-unlock')
        await expect(input).toBeVisible(wait)
        await pin.mistype(input)
        await unlock.click()
        await expect(page.getByTestId('device-protection-error')).toBeVisible(
          wait,
        )
        await expect(openVaultRow(page)).toHaveCount(0)
        await pin.confirm(input)
        await measureWordPin(page, WordPinAction.WebUnlock, async () => {
          await unlock.click()
          await expect(input).toBeHidden(wait)
        })
        await openVaultPage(page)
        expect(await openStoreId(page)).toBe(originalStoreId)
      }),
    )
  })
})
