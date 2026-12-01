import { test as nativeTest, type Page } from '@playwright/test'
import { expect, test } from './fixtures'
import {
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  expectFirstVaultOpen,
  startFirstRun,
} from './helpers'

declare global {
  interface Window {
    __releaseRecoveryStorageWork?: () => void
  }
}

type RecoveryStorageSnapshot = {
  readonly wrappedIdentityStored: boolean
  readonly registryStored: boolean
}

async function createProtectedVault(page: Page): Promise<void> {
  await page.goto('/app/')
  const chooser = page.getByTestId('login-create-vault-chooser')
  const vaultError = page.getByTestId('vault-error')
  await expect
    .poll(
      async () => (await chooser.isVisible()) || (await vaultError.isVisible()),
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    .toBe(true)
  if (await vaultError.isVisible()) {
    throw new Error(
      `Protected vault setup failed: ${await vaultError.innerText()}`,
    )
  }
  await startFirstRun(page)
  const createChoice = page.getByTestId('device-protection-create-new-choice')
  if (await createChoice.isVisible()) await createChoice.click()
  await page.getByTestId('device-protection-setup-btn').click()
  await expectFirstVaultOpen(page, 'Recovery test vault')
}

/**
 * Recovery sits under the vault's unlock: at once when this browser's key
 * cannot be read, otherwise after its passkey unlock fails there.
 */
async function openDeviceRecovery(page: Page): Promise<void> {
  const recovery = page.getByTestId('device-protection-recovery-btn')
  const row = page.getByTestId('identity-vault-row').first()
  const unlock = page.getByTestId('vault-panel-unlock')
  await expect
    .poll(
      async () => {
        if (await recovery.isVisible()) return 'recovery'
        if (await row.isVisible()) return 'row'
        return 'waiting'
      },
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    .not.toBe('waiting')
  if (await recovery.isVisible()) return
  await page.evaluate(() => {
    localStorage.setItem('nook_e2e_passkey_mode', 'cancel')
  })
  // A card's row opens its vault panel; a row no card lists unlocks at once.
  if (
    !(await unlock.isVisible()) &&
    (await row.getAttribute('aria-expanded')) !== 'true'
  ) {
    await row.click()
  }
  await expect(unlock.or(recovery).first()).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  if (!(await recovery.isVisible())) await unlock.click()
  await expect(recovery).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
}

/** After a reset this browser has no key: opening the vault sets one up. */
async function openDeviceSetup(page: Page): Promise<void> {
  const choice = page.getByTestId('device-protection-use-existing-choice')
  const row = page.getByTestId('identity-vault-row').first()
  await expect(choice.or(row).first()).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  if (!(await choice.isVisible())) await row.click()
  await expect(choice).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
}

async function expectDeviceKeyRecoveryInitiationAvailable(
  page: Page,
): Promise<void> {
  await expect(page.getByTestId('identity-vault-row').first()).toBeEnabled({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
}

async function readRecoveryStorage(
  page: Page,
): Promise<RecoveryStorageSnapshot> {
  return page.evaluate(
    () =>
      new Promise<RecoveryStorageSnapshot>((resolve, reject) => {
        const request = indexedDB.open('nook_db')
        request.onerror = () => reject(request.error)
        request.onsuccess = () => {
          const db = request.result
          const transaction = db.transaction('vault', 'readonly')
          const store = transaction.objectStore('vault')
          const legacyWrapped = store.get('device_identity_wrapped')
          const appKeyWrapped = store.get('app_key_wrapped')
          const identityKeyring = store.get('local_identity_keyring_v1')
          const registry = store.get('vault_registry')
          transaction.onerror = () => reject(transaction.error)
          transaction.oncomplete = () => {
            db.close()
            const keyringValue: unknown =
              typeof identityKeyring.result === 'string'
                ? JSON.parse(identityKeyring.result)
                : {}
            const entriesValue: unknown =
              typeof keyringValue === 'object' &&
              Object(keyringValue) === keyringValue
                ? Object.getOwnPropertyDescriptor(keyringValue, 'entries')
                    ?.value
                : {}
            const entryCount = Array.isArray(entriesValue)
              ? entriesValue.length
              : 0
            resolve({
              wrappedIdentityStored: Boolean(
                legacyWrapped.result || appKeyWrapped.result || entryCount > 0,
              ),
              registryStored: Boolean(registry.result),
            })
          }
        }
      }),
  )
}

test('waits for peer storage work before destructive identity recovery', async ({
  page,
}) => {
  await page.addInitScript(() => {
    localStorage.setItem('nook_e2e_manual_passkey', 'true')
  })
  await createProtectedVault(page)

  const peer = await page.context().newPage()
  await peer.goto('/app/')
  await expect
    .poll(() => peer.evaluate(() => Boolean(window.__nookVault)))
    .toBe(true)
  await peer.evaluate(() => {
    const peerVault = window.__nookVault
    if (!peerVault) throw new Error('Vault runtime is not exposed')
    void peerVault.enqueueStorage(async () => {
      await new Promise<void>((resolve) => {
        window.__releaseRecoveryStorageWork = resolve
        localStorage.setItem('nook_e2e_recovery_storage_started', 'true')
      })
      return peerVault.admitManager()
    })
  })
  await expect
    .poll(() =>
      page.evaluate(() =>
        localStorage.getItem('nook_e2e_recovery_storage_started'),
      ),
    )
    .toBe('true')

  await page.evaluate(() => {
    localStorage.setItem('nook_e2e_passkey_mode', 'cancel')
  })
  await page.reload()
  await openDeviceRecovery(page)
  page.once('dialog', (dialog) => dialog.accept())
  await page.getByTestId('device-protection-recovery-btn').click()

  await expect
    .poll(() =>
      peer.evaluate(() => {
        return window.__nookVault?.localDataDeletionStarted === true
      }),
    )
    .toBe(true)
  expect((await readRecoveryStorage(page)).wrappedIdentityStored).toBe(true)
  await peer.evaluate(() => {
    window.__releaseRecoveryStorageWork?.()
    delete window.__releaseRecoveryStorageWork
  })

  // The peer reloads once its storage work finishes and recovery has reset
  // the device key; an evaluation that the reload interrupts is read again
  // from the reloaded page.
  await expect
    .poll(
      () =>
        peer
          .evaluate(() => {
            return window.__nookVault?.localDataDeletionStarted !== false
          })
          .catch(() => true),
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    .toBe(false)
  const persisted = await readRecoveryStorage(page)
  expect(persisted.wrappedIdentityStored).toBe(false)
  expect(persisted.registryStored).toBe(true)
  await openDeviceSetup(page)
  await expect(
    page.getByTestId('device-protection-use-existing-choice'),
  ).toHaveText('Authenticate')
  await peer.evaluate(async () => {
    const peerVault = window.__nookVault
    if (!peerVault) throw new Error('Vault runtime is not exposed')
    await peerVault.enqueueStorage(async () => {
      sessionStorage.setItem('nook_e2e_peer_reinitialized', 'true')
      return peerVault.admitManager()
    })
  })
  await expect
    .poll(() =>
      peer.evaluate(() =>
        sessionStorage.getItem('nook_e2e_peer_reinitialized'),
      ),
    )
    .toBe('true')
  await peer.close()
})

test('keeps recovery reachable when the identity directory is corrupt', async ({
  page,
}) => {
  await page.addInitScript(() => {
    localStorage.setItem('nook_e2e_manual_passkey', 'true')
  })
  await createProtectedVault(page)
  await page.evaluate(
    () =>
      new Promise<void>((resolve, reject) => {
        const request = indexedDB.open('nook_db')
        request.onerror = () => reject(request.error)
        request.onsuccess = () => {
          const db = request.result
          const transaction = db.transaction('vault', 'readwrite')
          transaction
            .objectStore('vault')
            .put('{future-or-corrupt', 'identity_directory_v1')
          transaction.onerror = () => reject(transaction.error)
          transaction.oncomplete = () => {
            db.close()
            resolve()
          }
        }
      }),
  )

  await page.reload()
  await expectDeviceKeyRecoveryInitiationAvailable(page)
  await openDeviceRecovery(page)
  const recovery = page.getByTestId('device-protection-recovery-btn')
  await expect(recovery).toHaveText('Reset this browser')
  page.once('dialog', (dialog) => dialog.accept())
  await recovery.click()

  await openDeviceSetup(page)
  await expect(
    page.getByTestId('device-protection-use-existing-choice'),
  ).toHaveText('Authenticate')
  const persisted = await readRecoveryStorage(page)
  expect(persisted.wrappedIdentityStored).toBe(false)
  expect(persisted.registryStored).toBe(true)
})

test('uses a safe full reset when the identity directory is missing', async ({
  page,
}) => {
  await page.addInitScript(() => {
    localStorage.setItem('nook_e2e_manual_passkey', 'true')
  })
  await createProtectedVault(page)
  await page.evaluate(
    () =>
      new Promise<void>((resolve, reject) => {
        const request = indexedDB.open('nook_db')
        request.onerror = () => reject(request.error)
        request.onsuccess = () => {
          const db = request.result
          const transaction = db.transaction('vault', 'readwrite')
          transaction.objectStore('vault').delete('identity_directory_v1')
          transaction.onerror = () => reject(transaction.error)
          transaction.oncomplete = () => {
            db.close()
            resolve()
          }
        }
      }),
  )

  await page.reload()
  await expectDeviceKeyRecoveryInitiationAvailable(page)
  await openDeviceRecovery(page)
  page.once('dialog', (dialog) => dialog.accept())
  await page.getByTestId('device-protection-recovery-btn').click()

  await openDeviceSetup(page)
  await expect(
    page.getByTestId('device-protection-use-existing-choice'),
  ).toHaveText('Authenticate')
  const persisted = await readRecoveryStorage(page)
  expect(persisted.wrappedIdentityStored).toBe(false)
  expect(persisted.registryStored).toBe(true)
})

nativeTest.describe('native device passkey ceremonies', () => {
  // Use Playwright's isolated page directly so the normal passkey mock never
  // replaces navigator.credentials. The authenticator exists only in this test.
  nativeTest.beforeEach(({ browserName, baseURL }) => {
    test.skip(
      browserName !== 'chromium',
      'Virtual WebAuthn requires Chromium CDP',
    )
    test.skip(
      !baseURL ||
        !['localhost', '127.0.0.1', '[::1]'].includes(
          new URL(baseURL).hostname,
        ),
      'Both loopback hostnames must reach the same local test server',
    )
  })

  async function readNativeDeviceId(page: Page): Promise<string> {
    return page.evaluate(async () => {
      const vault = window.__nookVault
      if (!vault) throw new Error('Vault runtime is not exposed')
      await vault.waitForStorageChain()
      const manager = vault.admitManager()
      if (manager.isErr() || !manager.value.device_id) {
        throw new Error('No authenticated device identity')
      }
      return manager.value.device_id
    })
  }

  async function openProtection(page: Page, url: URL) {
    await page.goto(url.href)
    await startFirstRun(page)
    await expect(page.getByTestId('first-run-protect-step')).toBeVisible()
  }

  async function createAuthenticator(page: Page) {
    const session = await page.context().newCDPSession(page)
    await session.send('WebAuthn.enable')
    let registrations = 0
    session.on('WebAuthn.credentialAdded', () => {
      registrations += 1
    })
    await session.send('WebAuthn.addVirtualAuthenticator', {
      options: {
        protocol: 'ctap2',
        ctap2Version: 'ctap2_1',
        transport: 'internal',
        hasResidentKey: true,
        hasUserVerification: true,
        isUserVerified: true,
        hasPrf: true,
        automaticPresenceSimulation: true,
      },
    })
    return { session, registrations: () => registrations }
  }

  nativeTest(
    'recovers the same device on localhost with its original discoverable passkey',
    async ({ page, baseURL }) => {
      const url = new URL('/app/', baseURL)
      url.hostname = 'localhost'
      const authenticator = await createAuthenticator(page)
      await openProtection(page, url)
      await page.getByTestId('device-protection-use-existing-choice').click()
      await expect(page.getByRole('alert')).toHaveText(
        "Your passkey wasn't used",
      )
      expect(authenticator.registrations()).toBe(0)

      await page.getByTestId('device-protection-create-new-choice').click()
      await page.getByTestId('device-protection-setup-btn').click()
      await expect(page.getByTestId('first-run-vault-step')).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      const originalDevice = await readNativeDeviceId(page)
      expect(authenticator.registrations()).toBe(1)

      await page.goto('about:blank')
      // Model a fresh Nook installation with the original OS authenticator.
      await authenticator.session.send('Storage.clearDataForOrigin', {
        origin: url.origin,
        storageTypes: 'all',
      })
      await openProtection(page, url)
      await page.getByTestId('device-protection-use-existing-choice').click()
      await expect(page.getByTestId('first-run-vault-step')).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      expect((await readNativeDeviceId(page)) === originalDevice).toBe(true)
      expect(authenticator.registrations()).toBe(1)
      await expect(page.getByRole('alert')).toHaveCount(0)
    },
  )

  nativeTest(
    'explains the numeric loopback restriction for native authentication and registration',
    async ({ page, baseURL }) => {
      const url = new URL('/app/', baseURL)
      url.hostname = '127.0.0.1'
      const authenticator = await createAuthenticator(page)
      for (const action of [
        'device-protection-use-existing-choice',
        'device-protection-setup-btn',
      ]) {
        await openProtection(page, url)
        await expect(page.getByRole('alert')).toHaveCount(0)
        if (action === 'device-protection-setup-btn') {
          await page.getByTestId('device-protection-create-new-choice').click()
        }
        await page.getByTestId(action).click()
        await expect(page.getByRole('alert')).toHaveText(
          /blocked passkeys at this address.*localhost.*same port/i,
        )
        await expect(
          page.getByTestId('device-protection-pin-setup-btn'),
        ).toBeHidden()
        await expect(page.getByTestId('first-run-vault-step')).toHaveCount(0)
        expect(authenticator.registrations()).toBe(0)
      }
    },
  )
})
