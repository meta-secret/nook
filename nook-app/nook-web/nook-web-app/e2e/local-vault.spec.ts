import { readFileSync } from 'node:fs'
import { expect, test } from './fixtures'
import {
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  addSecret,
  assertVaultReady,
  BIP39_SAMPLE_WORDS,
  connectLocalVault,
  deleteSecret,
  disableLoginAutoUnlock,
  expandSecretRow,
  fillSeedPhraseGrid,
  flushNookLogPersistQueue,
  mockBip39Wordlist,
  readPersistedAppLogs,
  revealSecretInRow,
  UI_TIMEOUT_MS,
  uniqueSecretKey,
  unlockVaultOnLogin,
  waitForVaultAppMount,
  waitForVaultUnlocked,
  openManagePage,
  ManagePage,
  openVaultSection,
  VaultSection,
  expectLoginGateAfterLoad,
} from './helpers'

/** How far another tab has dropped its copy after this tab deleted it. */
enum OtherTabDropState {
  Unreachable = 'unreachable',
  NoVault = 'no-vault',
  StillAuthenticated = 'still-authenticated',
  SessionProbeKept = 'session-probe-kept',
  StorageRejected = 'storage-rejected',
  Dropped = 'dropped',
}
// The other tab's page reads the states from this plain copy of the enum.
const otherTabDropStates = { ...OtherTabDropState }

test.describe('local vault', () => {
  test.beforeEach(async ({ page }) => {
    await mockBip39Wordlist(page)
    await connectLocalVault(page)
  })

  test('adds, reveals, searches, copies, and deletes a secret', async ({
    page,
    context,
  }) => {
    const key = uniqueSecretKey('e2e-local')
    const value = 'super-secret-value-123'

    await addSecret(page, key, value)

    const row = page.getByTestId('secret-row').filter({ hasText: key })
    await expandSecretRow(page, key)
    await expect(row.getByText('••••••••••••••••')).toBeVisible()

    await revealSecretInRow(row)
    await expect(row.getByText(value)).toBeVisible()

    await page.getByTestId('search-secrets').fill(key)
    await expect(row).toBeVisible()
    await page.getByTestId('search-secrets').fill('no-such-secret')
    await expect(page.getByTestId('vault-empty-search')).toBeVisible()

    await page.getByTestId('search-secrets').fill('')
    // The type filter is a menu: open it to choose a type.
    await page.getByTestId('secret-type-filter').click()
    await expect(page.getByTestId('secret-type-filter-passkey')).toBeVisible()
    await page.getByTestId('secret-type-filter-secure-note').click()
    await expect(page.getByTestId('vault-empty-search')).toBeVisible()

    await page.getByTestId('secret-type-filter').click()
    await page.getByTestId('secret-type-filter-api-key').click()
    await expect(row).toBeVisible()
    await expect(row.getByText('••••••••••••••••')).toBeVisible()

    await page.getByTestId('secret-type-filter').click()
    await page.getByTestId('secret-type-filter-all').click()
    await expect(row).toBeVisible()

    await context.grantPermissions(['clipboard-read', 'clipboard-write'])
    await row.getByRole('button', { name: 'Copy secret' }).click()
    await expect(row.getByRole('button', { name: 'Copy secret' })).toBeVisible()

    await deleteSecret(page, key)
  })

  test('edits an existing secret and persists the replacement', async ({
    page,
  }) => {
    const originalKey = uniqueSecretKey('e2e-local-edit')
    const updatedKey = uniqueSecretKey('e2e-local-replaced')
    const originalValue = 'edit-me-original'
    const updatedValue = 'edit-me-updated'

    await addSecret(page, originalKey, originalValue)

    const originalRow = page
      .getByTestId('secret-row')
      .filter({ hasText: originalKey })
    await expandSecretRow(page, originalKey)
    await originalRow.getByTestId('edit-secret-btn').click()
    const editForm = page.getByTestId('edit-secret-form')
    await expect(editForm).toBeVisible()
    await expect(editForm.getByTestId('secret-label')).toHaveValue(originalKey)
    await expect(editForm.getByTestId('secret-value')).toHaveValue(
      originalValue,
    )

    await editForm.getByTestId('secret-label').fill(updatedKey)
    await editForm.getByTestId('secret-value').fill(updatedValue)
    await editForm.getByTestId('save-secret-btn').click()
    await expect(editForm).not.toBeVisible()
    await expect(originalRow).toHaveCount(0)

    const updatedRow = page
      .getByTestId('secret-row')
      .filter({ hasText: updatedKey })
    await expect(updatedRow).toBeVisible()
    await revealSecretInRow(updatedRow)
    await expect(updatedRow.getByText(updatedValue)).toBeVisible()

    // The reload should land on the login gate, not unlock the vault by itself.
    await disableLoginAutoUnlock(page)
    await page.reload()
    await page.waitForLoadState('domcontentloaded')
    await expectLoginGateAfterLoad(page)
    await unlockVaultOnLogin(page)
    await waitForVaultUnlocked(page)
    await assertVaultReady(page)

    const persistedRow = page
      .getByTestId('secret-row')
      .filter({ hasText: updatedKey })
    await expect(persistedRow).toBeVisible()
    await revealSecretInRow(persistedRow)
    await expect(persistedRow.getByText(updatedValue)).toBeVisible()

    await deleteSecret(page, updatedKey)
  })

  test('deletes the complete local browser copy from settings', async ({
    page,
  }) => {
    await addSecret(page, 'local-cleanup-proof', 'must-be-erased')
    await page.evaluate(async () => {
      type CleanupProbeTarget = {
        readonly databaseName: string
        readonly storeName: string
        readonly key: IDBValidKey
        readonly value:
          string | { readonly id: string; readonly handle: string }
        readonly inlineKey: boolean
      }

      const seedProbe = (target: CleanupProbeTarget) =>
        new Promise<void>((resolve, reject) => {
          const request = indexedDB.open(target.databaseName)
          request.onupgradeneeded = () => {
            if (
              target.databaseName === 'nook_file_sync' &&
              !request.result.objectStoreNames.contains(target.storeName)
            ) {
              request.result.createObjectStore(target.storeName, {
                keyPath: 'id',
              })
            }
          }
          request.onerror = () =>
            reject(
              ((v) =>
                v
                  ? v
                  : new Error(
                      `${target.databaseName} cleanup probe open failed`,
                    ))(request.error),
            )
          request.onsuccess = () => {
            const db = request.result
            const transaction = db.transaction(target.storeName, 'readwrite')
            const store = transaction.objectStore(target.storeName)
            if (target.inlineKey) {
              store.put(target.value)
            } else {
              store.put(target.value, target.key)
            }
            transaction.oncomplete = () => {
              db.close()
              resolve()
            }
            transaction.onerror = () =>
              reject(
                ((v) =>
                  v
                    ? v
                    : new Error(
                        `${target.databaseName} cleanup probe seed failed`,
                      ))(transaction.error),
              )
          }
        })

      localStorage.setItem('nook_cleanup_probe', 'local')
      sessionStorage.setItem('nook_cleanup_probe', 'session')
      document.cookie = 'nook_cleanup_probe=cookie; Path=/; SameSite=Lax'
      const cache = await caches.open('nook-cleanup-probe')
      await cache.put('/cleanup-probe', new Response('cached'))
      await Promise.all([
        seedProbe({
          databaseName: 'nook_db',
          storeName: 'vault',
          key: 'nook-cleanup-probe',
          value: 'nook-cleanup-probe',
          inlineKey: false,
        }),
        seedProbe({
          databaseName: 'nook_db',
          storeName: 'events',
          key: 'nook-cleanup-probe',
          value: 'nook-cleanup-probe',
          inlineKey: false,
        }),
        seedProbe({
          databaseName: 'nook_db',
          storeName: 'projections',
          key: 'nook-cleanup-probe',
          value: 'nook-cleanup-probe',
          inlineKey: false,
        }),
        seedProbe({
          databaseName: 'nook_db',
          storeName: 'provider_receipts',
          key: 'nook-cleanup-probe',
          value: 'nook-cleanup-probe',
          inlineKey: false,
        }),
        seedProbe({
          databaseName: 'nook_db',
          storeName: 'outbox',
          key: 'nook-cleanup-probe',
          value: 'nook-cleanup-probe',
          inlineKey: false,
        }),
        seedProbe({
          databaseName: 'nook_auth',
          storeName: 'auth',
          key: 'nook-cleanup-probe',
          value: 'nook-cleanup-probe',
          inlineKey: false,
        }),
        seedProbe({
          databaseName: 'nook_logs',
          storeName: 'logs',
          key: 'nook-cleanup-probe',
          value: 'nook-cleanup-probe',
          inlineKey: false,
        }),
        seedProbe({
          databaseName: 'nook_file_sync',
          storeName: 'directory_handles',
          key: 'nook-cleanup-probe',
          value: {
            id: 'nook-cleanup-probe',
            handle: 'probe',
          },
          inlineKey: true,
        }),
      ])
    })

    const otherTab = await page.context().newPage()
    await otherTab.goto('/app/')
    await waitForVaultAppMount(otherTab)
    await otherTab.evaluate(() => {
      sessionStorage.setItem('nook_cleanup_probe', 'other-tab-session')
    })

    await openManagePage(page, ManagePage.Settings)
    await expect(page.getByTestId('vault-danger-section')).toBeVisible()
    await page.getByTestId('delete-local-vault-button').click()
    await expect(
      page.getByTestId('delete-local-vault-confirmation'),
    ).toBeVisible()
    await page.getByTestId('delete-local-vault-cancel').click()
    await expect(
      page.getByTestId('delete-local-vault-confirmation'),
    ).not.toBeVisible()

    await page.getByTestId('delete-local-vault-button').click()
    await Promise.all([
      page.waitForURL((url) => url.pathname === '/setup'),
      page.getByTestId('delete-local-vault-confirm').click(),
    ])

    const remaining = await page.evaluate(async () => {
      type CleanupProbeTarget = {
        readonly databaseName: string
        readonly storeName: string
        readonly key: IDBValidKey
      }

      const probeIsPresent = (target: CleanupProbeTarget) =>
        new Promise<boolean>((resolve, reject) => {
          const request = indexedDB.open(target.databaseName)
          let recreated = false
          request.onupgradeneeded = () => {
            recreated = true
          }
          request.onerror = () =>
            reject(
              ((v) =>
                v ? v : new Error(`${target.databaseName} probe open failed`))(
                request.error,
              ),
            )
          request.onsuccess = () => {
            const db = request.result
            if (recreated || !db.objectStoreNames.contains(target.storeName)) {
              db.close()
              resolve(false)
              return
            }
            try {
              const transaction = db.transaction(target.storeName, 'readonly')
              const read = transaction
                .objectStore(target.storeName)
                .get(target.key)
              read.onsuccess = () => {
                db.close()
                resolve(Boolean(read.result))
              }
              read.onerror = () =>
                reject(
                  ((v) =>
                    v
                      ? v
                      : new Error(
                          `${target.databaseName} cleanup probe read failed`,
                        ))(read.error),
                )
            } catch {
              db.close()
              resolve(false)
            }
          }
        })
      const probePresence = await Promise.all([
        probeIsPresent({
          databaseName: 'nook_db',
          storeName: 'vault',
          key: 'nook-cleanup-probe',
        }),
        probeIsPresent({
          databaseName: 'nook_db',
          storeName: 'events',
          key: 'nook-cleanup-probe',
        }),
        probeIsPresent({
          databaseName: 'nook_db',
          storeName: 'projections',
          key: 'nook-cleanup-probe',
        }),
        probeIsPresent({
          databaseName: 'nook_db',
          storeName: 'provider_receipts',
          key: 'nook-cleanup-probe',
        }),
        probeIsPresent({
          databaseName: 'nook_db',
          storeName: 'outbox',
          key: 'nook-cleanup-probe',
        }),
        probeIsPresent({
          databaseName: 'nook_auth',
          storeName: 'auth',
          key: 'nook-cleanup-probe',
        }),
        probeIsPresent({
          databaseName: 'nook_logs',
          storeName: 'logs',
          key: 'nook-cleanup-probe',
        }),
        probeIsPresent({
          databaseName: 'nook_file_sync',
          storeName: 'directory_handles',
          key: 'nook-cleanup-probe',
        }),
      ])
      return {
        probePresence,
        localPresent: Boolean(localStorage.getItem('nook_cleanup_probe')),
        sessionPresent: Boolean(sessionStorage.getItem('nook_cleanup_probe')),
        caches: await caches.keys(),
        cookie: document.cookie,
      }
    })
    expect(remaining.probePresence).toEqual([
      false,
      false,
      false,
      false,
      false,
      false,
      false,
      false,
    ])
    expect(remaining.localPresent).toBe(false)
    expect(remaining.sessionPresent).toBe(false)
    expect(remaining.caches).not.toContain('nook-cleanup-probe')
    expect(remaining.cookie).not.toContain('nook_cleanup_probe=')
    // The other tab reloads as it drops its copy; an evaluation that the
    // reload interrupts is read again from the reloaded page. The poll names
    // the step the other tab has not reached, so a failure says which.
    await expect
      .poll(
        () =>
          otherTab
            .evaluate(async (state) => {
              const vault = window.__nookVault
              if (!vault) return state.NoVault
              if (vault.isAuthenticated) return state.StillAuthenticated
              const cleanupProbe = sessionStorage
                .getItem('nook_cleanup_probe')
                ?.valueOf()
              if (cleanupProbe) return state.SessionProbeKept
              try {
                await vault.enqueueStorage(() => vault.admitManager())
                return state.Dropped
              } catch {
                return state.StorageRejected
              }
            }, otherTabDropStates)
            .catch(() => OtherTabDropState.Unreachable),
        { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
      )
      .toBe(OtherTabDropState.Dropped)
    await otherTab.close()
  })

  test('password generator fills the secret value field', async ({ page }) => {
    await assertVaultReady(page)
    await page.getByTestId('add-secret-btn').click()
    await page.getByTestId('item-type-login').click()
    await page.getByTestId('password-generator-toggle').click()
    await page.getByTestId('secret-value').fill('')
    await page.getByTestId('generate-password-btn').click()
    const generated = await page.getByTestId('secret-value').inputValue()
    expect(generated.length).toBeGreaterThanOrEqual(8)
  })

  test('adds an API key without a website URL', async ({ page }) => {
    const value = 'sk-test-api-key-no-website'

    await page.getByTestId('add-secret-btn').click()
    await page.getByTestId('item-type-api-key').click()
    await page.getByTestId('secret-value').fill(value)
    await expect(page.getByTestId('save-secret-btn')).toBeEnabled()
    await page.getByTestId('save-secret-btn').click()

    const row = page
      .getByTestId('vault-group-api-key')
      .getByTestId('secret-row')
    await expect(row).toBeVisible({ timeout: UI_TIMEOUT_MS })
    await revealSecretInRow(row)
    await expect(row.getByText(value)).toBeVisible()
  })

  test('groups logins, API keys, and seed phrases', async ({ page }) => {
    await page.getByTestId('add-secret-btn').click()
    await page.getByTestId('item-type-login').click()
    await page.getByTestId('secret-label').fill('https://login.example.com')
    await page.getByTestId('login-username').fill('alice')
    await page.getByTestId('secret-value').fill('login-password')
    await page.getByTestId('login-notes').fill('Personal account')
    await page.getByTestId('save-secret-btn').click()

    await page.getByTestId('add-secret-btn').click()
    await page.getByTestId('item-type-api-key').click()
    await page.getByTestId('secret-label').fill('https://api.example.com')
    await page.getByTestId('secret-value').fill('api-key-value')
    await page.getByTestId('api-key-expiration').fill('2030-01-01')
    await page.getByTestId('save-secret-btn').click()

    await page.getByTestId('add-secret-btn').click()
    await page.getByTestId('item-type-seed-phrase').click()
    await page.getByTestId('secret-label').fill('Main wallet')
    await fillSeedPhraseGrid(page, BIP39_SAMPLE_WORDS)
    await expect(page.getByTestId('seed-phrase-valid')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })
    await page.getByTestId('save-secret-btn').click()

    const loginGroup = page.getByTestId('vault-group-login')
    await expect(loginGroup.getByTestId('secret-row-heading')).toHaveText(
      'login.example.com',
    )
    await expect(
      loginGroup
        .getByTestId('secret-row-fact-username')
        .getByTestId('secret-row-fact-text'),
    ).toHaveText('alice')
    await expandSecretRow(page, 'alice')
    await expect(page.getByTestId('vault-group-login')).toContainText(
      'login.example.com',
    )
    await expandSecretRow(page, 'api.example.com')
    await expect(page.getByTestId('vault-group-api-key')).toContainText(
      '2030-01-01',
    )
    await expect(page.getByTestId('vault-group-seed-phrase')).toContainText(
      'Main wallet',
    )
  })

  test('creates, edits, reloads, and deletes a secure note with markdown', async ({
    page,
  }) => {
    const title = uniqueSecretKey('e2e-note')
    const updatedTitle = `${title}-updated`
    const noteBody = '# Recovery\n\n- step one\n\nUse **backup** code `1234`.'
    const updatedBody =
      '# Updated recovery\n\n- step two\n\nUse **replacement** code `5678`.'

    await page.getByTestId('add-secret-btn').click()
    await page.getByTestId('item-type-secure-note').click()
    await page.getByTestId('secret-label').fill(title)
    await page.getByTestId('secret-value').fill(noteBody)
    await page.getByTestId('markdown-tab-preview').click()
    await expect(page.getByTestId('markdown-preview')).toContainText('Recovery')
    await expect(page.getByTestId('markdown-preview').locator('h1')).toHaveText(
      'Recovery',
    )
    await expect(
      page.getByTestId('markdown-preview').locator('strong'),
    ).toHaveText('backup')
    await expect(
      page.getByTestId('markdown-preview').locator('ul li'),
    ).toHaveCount(1)
    await page.getByTestId('save-secret-btn').click()

    const row = page.getByTestId('secret-row').filter({ hasText: title })
    await expect(page.getByTestId('vault-group-secure-note')).toBeVisible()
    await expect(row).toBeVisible()

    await revealSecretInRow(row)
    await expect(row.getByRole('heading', { name: 'Recovery' })).toBeVisible()
    await expect(row.getByText('backup')).toBeVisible()
    // The note's code, not digits that the timestamped title may contain.
    await expect(
      row.getByTestId('revealed-secret').getByText('1234', { exact: true }),
    ).toBeVisible()

    await row.getByTestId('edit-secret-btn').click()
    const editForm = page.getByTestId('edit-secret-form')
    await expect(editForm.getByTestId('secret-label')).toHaveValue(title)
    await expect(editForm.getByTestId('secret-value')).toHaveValue(noteBody)
    await editForm.getByTestId('secret-label').fill(updatedTitle)
    await editForm.getByTestId('secret-value').fill(updatedBody)
    await editForm.getByTestId('save-secret-btn').click()
    await expect(editForm).not.toBeVisible()
    await expect(
      page.getByRole('heading', { name: title, exact: true }),
    ).toHaveCount(0)

    // The reload should land on the login gate, not unlock the vault by itself.
    await disableLoginAutoUnlock(page)
    await page.reload()
    await page.waitForLoadState('domcontentloaded')
    await expectLoginGateAfterLoad(page)
    await unlockVaultOnLogin(page)
    await waitForVaultUnlocked(page)
    await assertVaultReady(page)
    await expect(
      page.getByRole('heading', { name: title, exact: true }),
    ).toHaveCount(0)

    const updatedRow = page
      .getByTestId('secret-row')
      .filter({ hasText: updatedTitle })
    await expect(updatedRow).toBeVisible()
    await revealSecretInRow(updatedRow)
    await expect(
      updatedRow.getByRole('heading', { name: 'Updated recovery' }),
    ).toBeVisible()
    await expect(updatedRow.getByText('replacement')).toBeVisible()
    await expect(
      updatedRow
        .getByTestId('revealed-secret')
        .getByText('5678', { exact: true }),
    ).toBeVisible()

    await deleteSecret(page, updatedTitle)
  })

  test('validates, masks, persists, and keeps credit-card secrets out of logs', async ({
    page,
    context,
  }) => {
    const title = uniqueSecretKey('e2e-card')
    const updatedTitle = `${title}-updated`
    const cardNumber = '4111111111111111'
    const cvv = '123'
    const notes = 'private billing note'

    await openVaultSection(page, VaultSection.PersonalData)
    await page.getByTestId('add-secret-btn').click()
    await page.getByTestId('item-type-credit-card').click()
    await page.getByTestId('secret-label').fill(title)
    await page.getByTestId('credit-card-cardholder').fill('Ada Lovelace')
    await page.getByTestId('credit-card-number').fill('4111111111111112')
    await page.getByTestId('credit-card-exp-month').fill('12')
    await page.getByTestId('credit-card-exp-year').fill('2030')
    await page.getByTestId('credit-card-cvv').fill(cvv)
    await page.getByTestId('credit-card-notes').fill(notes)
    await page.getByTestId('save-secret-btn').click()
    await expect(page.getByTestId('secret-form-error')).toBeVisible()

    await page.getByTestId('credit-card-number').fill(cardNumber)
    await page.getByTestId('save-secret-btn').click()

    const row = page.getByTestId('secret-row').filter({ hasText: title })
    await expect(row).toBeVisible({ timeout: UI_TIMEOUT_MS })
    await expect(row).toContainText('1111')
    await expect(row).not.toContainText(cardNumber)
    await expandSecretRow(page, title)
    await expect(row.getByTestId('credit-card-number-value')).toHaveText(
      '•••• 1111',
    )
    await expect(row.getByTestId('credit-card-cvv-value')).toHaveText('•••')

    await revealSecretInRow(row)
    await expect(row.getByTestId('credit-card-number-value')).toHaveText(
      cardNumber,
    )
    await expect(row.getByTestId('credit-card-cvv-value')).toHaveText(cvv)
    await expect(row).toContainText(notes)

    await context.grantPermissions(['clipboard-read', 'clipboard-write'])
    await row.getByRole('button', { name: 'Copy name on card' }).click()
    await expect
      .poll(() => page.evaluate(() => navigator.clipboard.readText()))
      .toBe('Ada Lovelace')
    await row.getByRole('button', { name: 'Copy card number' }).click()
    await expect
      .poll(() => page.evaluate(() => navigator.clipboard.readText()))
      .toBe(cardNumber)
    await row.getByRole('button', { name: 'Copy expiration' }).click()
    await expect
      .poll(() => page.evaluate(() => navigator.clipboard.readText()))
      .toBe('12/2030')
    await row.getByRole('button', { name: 'Copy security code' }).click()
    await expect
      .poll(() => page.evaluate(() => navigator.clipboard.readText()))
      .toBe(cvv)

    await flushNookLogPersistQueue(page)
    const logs = await readPersistedAppLogs(page, 500)
    const serializedLogPayloads = JSON.stringify(
      logs.map(({ message, data }) => ({ message, data })),
    )
    expect(serializedLogPayloads).not.toContain(cardNumber)
    expect(serializedLogPayloads).not.toContain(cvv)
    expect(serializedLogPayloads).not.toContain(notes)

    await row.getByTestId('edit-secret-btn').click()
    const editForm = page.getByTestId('edit-secret-form')
    await expect(editForm.getByTestId('credit-card-number')).toHaveValue(
      cardNumber,
    )
    await editForm.getByTestId('secret-label').fill(updatedTitle)
    await editForm.getByTestId('credit-card-cvv').fill('9876')
    await editForm.getByTestId('save-secret-btn').click()
    await expect(editForm).not.toBeVisible()
    await expect(
      page.getByRole('heading', { name: title, exact: true }),
    ).toHaveCount(0)
    await expect(
      page.getByTestId('secret-row').filter({ hasText: updatedTitle }),
    ).toBeVisible()
    await flushNookLogPersistQueue(page)
    const replacementLogs = await readPersistedAppLogs(page, 500)
    const serializedReplacementLogPayloads = JSON.stringify(
      replacementLogs.map(({ message, data }) => ({ message, data })),
    )
    expect(serializedReplacementLogPayloads).not.toContain(cardNumber)
    expect(serializedReplacementLogPayloads).not.toContain('9876')
    expect(serializedReplacementLogPayloads).not.toContain(notes)

    // The reload should land on the login gate, not unlock the vault by itself.
    await disableLoginAutoUnlock(page)
    await page.reload()
    await page.waitForLoadState('domcontentloaded')
    await expectLoginGateAfterLoad(page)
    await unlockVaultOnLogin(page)
    await waitForVaultUnlocked(page)
    await assertVaultReady(page)
    await openVaultSection(page, VaultSection.PersonalData)

    const persistedRow = page
      .getByTestId('secret-row')
      .filter({ hasText: updatedTitle })
    await expect(persistedRow).toBeVisible()
    await revealSecretInRow(persistedRow)
    await expect(
      persistedRow.getByTestId('credit-card-number-value'),
    ).toHaveText(cardNumber)
    await expect(persistedRow.getByTestId('credit-card-cvv-value')).toHaveText(
      '9876',
    )

    await deleteSecret(page, updatedTitle)
  })

  test('adds, reveals, and downloads a file attachment', async ({ page }) => {
    const title = uniqueSecretKey('e2e-file')
    const fileContents = 'nook file attachment payload'
    const fileContentsBase64 = Buffer.from(fileContents, 'utf8').toString(
      'base64',
    )

    await page.getByTestId('add-secret-btn').click()
    await page.getByTestId('item-type-file-attachment').click()
    await page.getByTestId('file-attachment-title').fill(title)
    await page.getByTestId('file-attachment-input').setInputFiles({
      name: 'recovery.txt',
      mimeType: 'text/plain',
      buffer: Buffer.from(fileContents, 'utf8'),
    })
    await expect(page.getByTestId('file-attachment-selected')).toContainText(
      'recovery.txt',
    )
    await page.getByTestId('save-secret-btn').click()

    const row = page.getByTestId('secret-row').filter({ hasText: title })
    await expect(page.getByTestId('vault-group-file-attachment')).toBeVisible()
    await expect(row).toBeVisible()
    await expect(row).not.toContainText(fileContents)
    await expect(row).not.toContainText(fileContentsBase64)

    await expandSecretRow(page, title)
    await expect(row.getByTestId('file-attachment-name')).toHaveText(
      'recovery.txt',
    )
    await expect(row).not.toContainText(fileContents)
    await expect(row).not.toContainText(fileContentsBase64)
    await revealSecretInRow(row)
    const downloadPromise = page.waitForEvent('download')
    await row.getByTestId('download-file-attachment-btn').click()
    const download = await downloadPromise
    expect(download.suggestedFilename()).toBe('recovery.txt')
    const downloadPath = await download.path()
    expect(downloadPath).toBeTruthy()
    if (typeof downloadPath !== 'string') {
      throw new Error('attachment download path was not available.')
    }
    expect(readFileSync(downloadPath, 'utf8')).toBe(fileContents)

    await flushNookLogPersistQueue(page)
    const logs = await readPersistedAppLogs(page, 500)
    const serializedLogPayloads = JSON.stringify(
      logs.map(({ message, data }) => ({ message, data })),
    )
    expect(serializedLogPayloads).not.toContain(fileContents)
    expect(serializedLogPayloads).not.toContain(fileContentsBase64)

    await deleteSecret(page, title)
  })

  test('rejects a file attachment above the documented one MiB limit', async ({
    page,
  }) => {
    await page.getByTestId('add-secret-btn').click()
    await page.getByTestId('item-type-file-attachment').click()
    await page.getByTestId('file-attachment-input').setInputFiles({
      name: 'oversized.bin',
      mimeType: 'application/octet-stream',
      buffer: Buffer.alloc(1_048_577, 7),
    })

    await expect(page.getByTestId('file-attachment-error')).toBeVisible()
    await expect(page.getByTestId('file-attachment-selected')).toHaveCount(0)
    await expect(page.getByTestId('save-secret-btn')).toBeDisabled()
    await expect(page.getByTestId('vault-group-file-attachment')).toHaveCount(0)
  })

  test('adds an authenticator with a simple setup-key form and live TOTP code', async ({
    page,
  }) => {
    const issuer = uniqueSecretKey('e2e-authenticator')
    const account = `${issuer}@example.com`

    await page.getByTestId('add-secret-btn').click()
    await page.getByTestId('item-type-authenticator').click()
    await page.getByTestId('authenticator-issuer').fill(issuer)
    await page.getByTestId('authenticator-account').fill(account)
    await page.getByTestId('authenticator-secret').fill('not-valid!')
    await expect(page.getByTestId('authenticator-algorithm')).toHaveCount(0)
    await expect(page.getByTestId('authenticator-digits')).toHaveCount(0)
    await expect(page.getByTestId('authenticator-period')).toHaveCount(0)
    await expect(page.getByTestId('authenticator-backup-codes')).toHaveCount(0)
    await page.getByTestId('save-secret-btn').click()
    await expect(page.getByTestId('secret-form-error')).toBeVisible()
    await expect(page.getByTestId('secret-form-error')).toContainText(
      'Enter a valid Base32 authenticator secret.',
    )

    await page.getByTestId('authenticator-secret').fill('JBSWY3DPEHPK3PXP')
    await page.getByTestId('save-secret-btn').click()

    const row = page.getByTestId('secret-row').filter({ hasText: account })
    await expect(row).toBeVisible({ timeout: UI_TIMEOUT_MS })
    await row.getByTestId('secret-row-toggle').click()
    await expect(row.getByTestId('authenticator-current-code')).toHaveText(
      '••••••',
    )
    await expect(row.getByTestId('authenticator-backup-codes')).toHaveCount(0)

    await revealSecretInRow(row)
    await expect(row.getByTestId('authenticator-current-code')).toHaveText(
      /^\d{6}$/,
      { timeout: UI_TIMEOUT_MS },
    )

    await expect(row.getByText('JBSWY3DPEHPK3PXP')).toBeVisible()

    await deleteSecret(page, issuer)
  })

  test('adds a non-default authenticator from an otpauth URI without separate protocol controls', async ({
    page,
  }) => {
    const issuer = uniqueSecretKey('e2e-authenticator-uri')
    const account = `${issuer}+alerts@example.com`
    const uri = `otpauth://totp/${encodeURIComponent(`${issuer}:${account}`)}?secret=JBSWY3DPEHPK3PXP&issuer=${encodeURIComponent(issuer)}&algorithm=SHA256&digits=8&period=45`

    await page.getByTestId('add-secret-btn').click()
    await page.getByTestId('item-type-authenticator').click()
    await page.getByTestId('authenticator-secret').fill(uri)
    await expect(page.getByTestId('save-secret-btn')).toBeEnabled()
    await page.getByTestId('save-secret-btn').click()

    const row = page.getByTestId('secret-row').filter({ hasText: account })
    await expect(row).toBeVisible({ timeout: UI_TIMEOUT_MS })
    await row.getByTestId('secret-row-toggle').click()
    await revealSecretInRow(row)
    await expect(row.getByTestId('authenticator-current-code')).toHaveText(
      /^\d{8}$/,
      { timeout: UI_TIMEOUT_MS },
    )
    await expect(row.getByTestId('authenticator-current-code')).toHaveAttribute(
      'data-period',
      '45',
    )

    await deleteSecret(page, issuer)
  })

  test('persists secrets after reload', async ({ page }) => {
    const key = uniqueSecretKey('e2e-local-persist')
    const value = 'persist-me'

    await addSecret(page, key, value)
    // The reload should land on the login gate, not unlock the vault by itself.
    await disableLoginAutoUnlock(page)
    await page.reload()
    await page.waitForLoadState('domcontentloaded')
    await expectLoginGateAfterLoad(page)
    await unlockVaultOnLogin(page)
    await waitForVaultUnlocked(page)
    await assertVaultReady(page)

    const row = page.getByTestId('secret-row').filter({ hasText: key })
    await expect(row).toBeVisible()
    await revealSecretInRow(row)
    await expect(row.getByText(value)).toBeVisible()

    await deleteSecret(page, key)
  })
})
