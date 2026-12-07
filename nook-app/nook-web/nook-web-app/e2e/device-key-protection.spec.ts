import type { Browser, BrowserContext, Page } from '@playwright/test'
import { expect, test } from './fixtures'
import {
  addSecret,
  createIsolatedContext,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  expectFirstVaultOpen,
  expectLoginGateAfterLoad,
  keepVaultIdleLockDisabled,
  openStoreId,
  waitForVaultOperationsIdle,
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
  openKeysPage,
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
  await expect(setupButton).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await expect(setupButton).toBeEnabled({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await setupButton.click({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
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

/** A PIN-protected browser asks for its PIN on the card when the selected
 * vault is unlocked from its panel. */
async function openCardPinPrompt(page: Page) {
  const pin = page.getByTestId('card-pin-input')
  await expect(
    pin.or(page.getByTestId('identity-vault-row')).first(),
  ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  if (!(await pin.isVisible())) await openVaultPanelAndUnlock(page)
  await expect(pin).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
}

async function unlockExistingVaultWithPasskey(page: Page) {
  await expect(page.getByTestId('passkey-auth-overlay')).toBeHidden()
  const unlockVaultButton = page.getByTestId('identity-vault-row').first()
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

interface LocalIdentityKeyringEntrySnapshot {
  identityId: string
  appId: string
  wrappedAppKey: {
    protection: string
    ciphertext?: string
  }
}

enum IdentityDirectorySelectionKind {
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

async function readActiveIdentityKeyringEntry(
  page: Page,
): Promise<LocalIdentityKeyringEntrySnapshot> {
  const rawDirectory = await readRequiredVaultString({
    page,
    key: 'identity_directory_v1',
  })
  const rawKeyring = await readRequiredVaultString({
    page,
    key: 'local_identity_keyring_v1',
  })
  const directoryRecord = requireRecord(
    parseJson(rawDirectory),
    'identity directory',
  )
  const selectionRecord = requireRecord(
    directoryRecord.selection,
    'identity directory selection',
  )
  const kind = readStringProperty(
    selectionRecord,
    'kind',
    'identity directory selection',
  )
  if (
    kind !== IdentityDirectorySelectionKind.Empty &&
    kind !== IdentityDirectorySelectionKind.Selected
  ) {
    throw new Error(`Unknown identity directory selection kind: ${kind}`)
  }
  if (kind === IdentityDirectorySelectionKind.Empty)
    throw new Error('No local identity keyring entry is selected.')
  const selectedIdentityId = readStringProperty(
    selectionRecord,
    'identityId',
    'identity directory selection',
  )

  const keyringRecord = requireRecord(parseJson(rawKeyring), 'identity keyring')
  const entriesValue = keyringRecord.entries
  if (!Array.isArray(entriesValue)) {
    throw new Error('Identity keyring entries were not an array.')
  }
  const entries: LocalIdentityKeyringEntrySnapshot[] = []
  for (const entryValue of entriesValue) {
    const entryRecord = requireRecord(entryValue, 'identity keyring entry')
    const wrappedRecord = requireRecord(
      entryRecord.wrappedAppKey,
      'identity keyring wrapped app key',
    )
    const protection = readStringProperty(
      wrappedRecord,
      'protection',
      'identity keyring wrapped app key',
    )
    const wrappedAppKey =
      'ciphertext' in wrappedRecord
        ? {
            protection,
            ciphertext: readStringProperty(
              wrappedRecord,
              'ciphertext',
              'identity keyring wrapped app key',
            ),
          }
        : { protection }
    entries.push({
      identityId: readStringProperty(
        entryRecord,
        'identityId',
        'identity keyring entry',
      ),
      appId: readStringProperty(entryRecord, 'appId', 'identity keyring entry'),
      wrappedAppKey,
    })
  }
  const entry = entries.find(
    (candidate) => candidate.identityId === selectedIdentityId,
  )
  if (!entry) {
    throw new Error(
      `Selected local identity keyring entry is missing: ${selectedIdentityId}`,
    )
  }
  return entry
}

async function readPersistedDeviceIdentity(page: Page): Promise<string> {
  const entry = await readActiveIdentityKeyringEntry(page)
  return JSON.stringify(entry.wrappedAppKey)
}

async function readDeviceId(page: Page): Promise<string> {
  const entry = await readActiveIdentityKeyringEntry(page)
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
          store.delete('device_id')
          store.delete('device_identity_wrapped')
          store.delete('app_id')
          store.delete('app_key_wrapped')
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
  test('offers authentication followed by explicit enrollment on a new device', async ({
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
      name: 'Use a saved passkey',
      exact: true,
    })
    const create = dock.getByTestId('device-protection-create-new-choice')
    await page.keyboard.press('Shift+Tab')
    await expect(back).toBeFocused()
    await page.keyboard.press('Tab')
    await expect(existing).toBeFocused()
    await page.keyboard.press('Tab')
    await expect(create).toBeFocused()
    await expect(
      dock.getByTestId('device-protection-options-toggle'),
    ).toHaveCount(0)
    await expect(dock.getByTestId('device-protection-step')).toHaveCount(0)
    await expect(dock.getByTestId('mode-group-device')).toBeHidden()
    await create.press('Enter')
    await expect(dock.getByTestId('device-protection-setup-btn')).toBeFocused()
    await expect(dock.getByTestId('mode-group-device')).toBeHidden()
    const advanced = dock.getByTestId('device-protection-options-toggle')
    await expect(advanced).toHaveText('Advanced settings')
    await advanced.press('Enter')
    await expect(dock.getByRole('radio', { checked: true })).toBeVisible()
    await expect(existing).toBeEnabled()
    await expect(create).toHaveAttribute('aria-expanded', 'true')
    await create.press('Enter')
    await expect(create).toBeFocused()
    await back.press('Enter')
    await expect(
      page.getByTestId('first-run-create-identity-btn'),
    ).toBeFocused()
    await expect(page.getByTestId('first-run-storage-step')).toHaveCount(0)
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
        page.getByTestId('sentinel-onboarding-identity'),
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
    await expect(page.getByTestId('identity-card')).toHaveCount(0)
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
    await expect(page.getByTestId('identity-vault-row').first()).toBeVisible()
    await expect(page.getByTestId('passkey-auth-overlay')).toHaveCount(0)
    await expect(page.getByTestId('identity-vault-row').first()).toBeEnabled()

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

  test('falls back to PIN wrapping when the authenticator does not support PRF', async ({
    page,
  }) => {
    await page.addInitScript(() => {
      localStorage.setItem('nook_e2e_manual_passkey', 'true')
      localStorage.setItem('nook_e2e_passkey_mode', 'unsupported')
    })
    await page.goto('/app/')
    await openFirstRunProtection(page)
    await clickDeviceProtectionSetup(page)

    await expect(page.getByTestId('device-protection-error')).toContainText(
      'does not support WebAuthn PRF',
    )
    await page.getByTestId('device-protection-pin-input').fill('123456')
    await page.getByTestId('device-protection-pin-confirm').fill('123456')
    await page.getByTestId('device-protection-pin-setup-btn').click()
    await expectFirstVaultOpen(page)
    // The PIN unlock finishes after the vault shows and starts a fresh idle
    // tracker; keep the e2e idle lock off for the rest of the test.
    await keepVaultIdleLockDisabled(page)

    const wrapped = await readPersistedDeviceIdentity(page)
    expect(wrapped).toContain('"protection":"pin"')
    expect(wrapped).not.toContain('AGE-SECRET-KEY-')

    // Opening Keys while the PIN unlock still settles fails to read access
    // metadata; wait for the vault to go quiet first.
    await waitForVaultOperationsIdle(page)
    await openKeysPage(page)
    await expect(page.getByTestId('identity-key')).toContainText(
      'PIN or passphrase',
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )

    // Unlocking the selected vault from its panel asks for the PIN on its
    // card; a wrong PIN stays there with this browser's PIN recovery.
    await openVaultPage(page)
    await expectFirstVaultOpen(page)
    await page.getByTestId('header-lock-vault-btn').click()
    await openCardPinPrompt(page)
    await page.getByTestId('card-pin-input').fill('000000')
    await page.getByTestId('card-pin-submit').click()
    await expect(page.getByTestId('card-pin-error')).toContainText(
      'The PIN or passphrase did not unlock this browser. Check it and try again.',
    )
    await expect(page.getByTestId('device-recovery')).toHaveAttribute(
      'data-kind',
      'pin',
    )
    await expect(page.getByTestId('passkey-auth-overlay')).toHaveCount(0)
    await page.getByTestId('card-pin-input').fill('123456')
    await page.getByTestId('card-pin-submit').click()
    await expectFirstVaultOpen(page)

    await page.reload()
    await openCardPinPrompt(page)
    await page.getByTestId('card-pin-input').fill('123456')
    await page.getByTestId('card-pin-submit').click()
    await expectFirstVaultOpen(page)
  })

  test('falls back to PIN setup when passkeys are unavailable', async ({
    page,
  }) => {
    await page.addInitScript(() => {
      localStorage.setItem('nook_e2e_manual_passkey', 'true')
      localStorage.setItem('nook_e2e_passkey_mode', 'unavailable')
    })
    await page.goto('/app/')
    await openFirstRunProtection(page)
    await clickDeviceProtectionSetup(page)

    await expect(page.getByTestId('device-protection-error')).toContainText(
      'Passkeys are unavailable in this browser profile',
    )
    await expect(
      page.getByTestId('device-protection-pin-setup-btn'),
    ).toBeVisible()
    await expect(page.getByTestId('device-protection-setup-btn')).toBeHidden()
    const entry = await waitForPersistedAppLog(page, {
      scope: 'vault-device-protection',
      level: 'info',
      messageIncludes: 'passkeys unavailable; PIN offered',
    })
    expect(((v) => (v ? v : ''))(entry.data)).toContain('passkey_unavailable')
  })

  test('falls back to a new PIN identity when passkey recovery is unavailable', async ({
    page,
  }) => {
    await page.addInitScript(() => {
      localStorage.setItem('nook_e2e_manual_passkey', 'true')
      localStorage.setItem('nook_e2e_passkey_mode', 'unavailable')
    })
    await page.goto('/app/')
    await openFirstRunProtection(page)
    await page.getByTestId('device-protection-use-existing-choice').click()

    await expect(page.getByTestId('device-protection-error')).toContainText(
      'Set a local PIN or passphrase to protect a new device key instead',
    )
    await expect(
      page.getByTestId('device-protection-pin-setup-btn'),
    ).toBeVisible()
    await expect(page.getByTestId('device-protection-setup-btn')).toBeHidden()
  })

  for (const scenario of [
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
      await expect(
        page.getByTestId('device-protection-pin-setup-btn'),
      ).toBeHidden()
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
    await expect(
      page.getByTestId('device-protection-pin-setup-btn'),
    ).toBeHidden()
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
      .getByRole('button', { name: 'Use a saved passkey', exact: true })
      .click()
    await expect(page.getByTestId('first-run-storage-step')).toBeVisible()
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
    await expect(
      page.getByTestId('device-protection-create-new-choice'),
    ).toBeEnabled()
    await expect(page.getByTestId('first-run-storage-step')).toHaveCount(0)
    await expect(
      page.getByTestId('device-protection-pin-setup-btn'),
    ).toBeHidden()
    expect(
      await page.evaluate(
        () => sessionStorage.getItem('e2e-implicit-enrollment') === 'called',
      ),
    ).toBe(false)
    await page.evaluate(() => localStorage.removeItem('nook_e2e_passkey_mode'))
    await page.getByTestId('device-protection-create-new-choice').click()
    expect(
      await page.evaluate(
        () => sessionStorage.getItem('e2e-implicit-enrollment') === 'called',
      ),
    ).toBe(false)
    await page.getByTestId('device-protection-setup-btn').click()
    await expect(page.getByTestId('first-run-storage-step')).toBeVisible()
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
