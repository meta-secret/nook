import { generateKeyPairSync, randomBytes } from 'node:crypto'
import { readFileSync } from 'node:fs'
import type { Locator, Page } from '@playwright/test'
import enLocale from '../../../nook-platform/nook-app-common/locales/en.json' with { type: 'json' }
import protonPasskey from '../../../nook-platform/nook-core/src/secrets/fixtures/synthetic_proton_passkey.json' with { type: 'json' }
import { expect, test } from './fixtures'
import {
  connectLocalVault,
  disableVaultIdleLock,
  flushNookLogPersistQueue,
  mockBip39Wordlist,
  openPasswordManagerImport,
  submitPasswordManagerImport,
  readPersistedAppLogs,
  revealSecretInRow,
  storedZip,
  openVaultPage,
  openVaultSection,
  VaultSection,
  openManagePage,
  ManagePage,
} from './helpers'

declare global {
  interface Window {
    __nookClipboardRead: () => Promise<string>
    __nookClipboardWrite: (value: string) => Promise<void>
  }
}

type StoredSearchRow = { key: string; value: string }

/** Disposable test material, created in memory for one import and its retry. */
function syntheticPasskey() {
  const { privateKey } = generateKeyPairSync('ec', { namedCurve: 'prime256v1' })
  return {
    id: randomBytes(32).toString('base64url'),
    userHandle: randomBytes(16).toString('base64url'),
    pkcs8: privateKey.export({ format: 'der', type: 'pkcs8' }),
  }
}

async function expectSkippedPasskey(result: Locator) {
  await expect(result).toContainText('2 unsupported')
  await expect(result.getByTestId('import-skipped-passkeys')).toHaveText(
    enLocale.import_feedback.skipped_passkeys.replace('{count}', '1'),
  )
}

async function expectImportedPasskey(page: Page, id: string) {
  const row = page.getByTestId('vault-group-passkey')
  await expect(row).toHaveCount(1)
  await row.getByTestId('secret-row-toggle').click()
  await expect(row.getByTestId('passkey-credential-id')).toContainText(id)
  await expect(row.getByTestId('passkey-algorithm')).toContainText('ES256')
}

/** Every search-catalog row the browser holds in IndexedDB. */
function storedSearchRows(page: Page): Promise<StoredSearchRow[]> {
  return page.evaluate(
    () =>
      new Promise<StoredSearchRow[]>((resolve, reject) => {
        const request = indexedDB.open('nook_db')
        request.onerror = () => reject(request.error)
        request.onsuccess = () => {
          const cursor = request.result
            .transaction('vault', 'readonly')
            .objectStore('vault')
            .openCursor()
          const rows: StoredSearchRow[] = []
          cursor.onerror = () => reject(cursor.error)
          cursor.onsuccess = () => {
            const current = cursor.result
            if (!current) return resolve(rows)
            if (
              typeof current.key === 'string' &&
              current.key.startsWith('secret_search')
            )
              rows.push({ key: current.key, value: String(current.value) })
            current.continue()
          }
        }
      }),
  )
}

test.describe('local vault', () => {
  test.beforeEach(async ({ page }) => {
    let clipboardText = ''
    await page.exposeFunction('__nookClipboardRead', () => clipboardText)
    await page.exposeFunction('__nookClipboardWrite', (value: string) => {
      clipboardText = value
    })
    await page.addInitScript(() => {
      Object.defineProperty(navigator, 'clipboard', {
        configurable: true,
        value: {
          readText: () => window.__nookClipboardRead(),
          writeText: (value: string) => window.__nookClipboardWrite(value),
        },
      })
    })
    await mockBip39Wordlist(page)
    await connectLocalVault(page)
  })

  test('keeps password-manager import forms folded until selected', async ({
    page,
  }) => {
    await openManagePage(page, ManagePage.Import)
    await expect(page.getByTestId('vault-import-export-section')).toBeVisible()

    const bitwardenSection = page.getByTestId('bitwarden-import-section')
    const keepassXcSection = page.getByTestId('keepassxc-import-section')
    const lastPassSection = page.getByTestId('lastpass-import-section')
    const keeperSection = page.getByTestId('keeper-import-section')
    const onePasswordSection = page.getByTestId('onepassword-import-section')
    const applePasswordsSection = page.getByTestId(
      'apple-passwords-import-section',
    )
    const chromePasswordsSection = page.getByTestId(
      'chrome-passwords-import-section',
    )
    const googleAuthenticatorSection = page.getByTestId(
      'google-authenticator-import-section',
    )
    const bitwardenToggle = bitwardenSection.getByRole('button').first()
    const keepassXcToggle = keepassXcSection.getByRole('button').first()
    const lastPassToggle = lastPassSection.getByRole('button').first()
    const keeperToggle = keeperSection.getByRole('button').first()
    const onePasswordToggle = onePasswordSection.getByRole('button').first()
    const applePasswordsToggle = applePasswordsSection
      .getByRole('button')
      .first()
    const chromePasswordsToggle = chromePasswordsSection
      .getByRole('button')
      .first()
    const googleAuthenticatorToggle = googleAuthenticatorSection
      .getByRole('button')
      .first()

    await expect(applePasswordsSection).toBeVisible()
    await expect(chromePasswordsSection).toBeVisible()
    await expect(googleAuthenticatorSection).toBeVisible()
    await expect(bitwardenSection).toBeVisible()
    await expect(keepassXcSection).toBeVisible()
    await expect(lastPassSection).toBeVisible()
    await expect(keeperSection).toBeVisible()
    await expect(onePasswordSection).toBeVisible()
    await expect(applePasswordsToggle).toHaveAttribute('aria-expanded', 'false')
    await expect(chromePasswordsToggle).toHaveAttribute(
      'aria-expanded',
      'false',
    )
    await expect(googleAuthenticatorToggle).toHaveAttribute(
      'aria-expanded',
      'false',
    )
    await expect(bitwardenToggle).toHaveAttribute('aria-expanded', 'false')
    await expect(keepassXcToggle).toHaveAttribute('aria-expanded', 'false')
    await expect(lastPassToggle).toHaveAttribute('aria-expanded', 'false')
    await expect(keeperToggle).toHaveAttribute('aria-expanded', 'false')
    await expect(onePasswordToggle).toHaveAttribute('aria-expanded', 'false')
    await expect(
      page.getByTestId('apple-passwords-import-panel'),
    ).not.toBeVisible()
    await expect(
      page.getByTestId('chrome-passwords-import-panel'),
    ).not.toBeVisible()
    await expect(
      page.getByTestId('google-authenticator-import-panel'),
    ).not.toBeVisible()
    await expect(page.getByTestId('bitwarden-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('keepassxc-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('keeper-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('onepassword-import-panel')).not.toBeVisible()

    await applePasswordsToggle.click()
    await expect(page.getByTestId('apple-passwords-import-panel')).toBeVisible()
    await expect(
      page.getByTestId('chrome-passwords-import-panel'),
    ).not.toBeVisible()
    await expect(page.getByTestId('bitwarden-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('keepassxc-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('lastpass-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('keeper-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('onepassword-import-panel')).not.toBeVisible()

    await bitwardenToggle.click()
    await expect(
      page.getByTestId('apple-passwords-import-panel'),
    ).not.toBeVisible()
    await expect(
      page.getByTestId('chrome-passwords-import-panel'),
    ).not.toBeVisible()
    await expect(page.getByTestId('bitwarden-import-panel')).toBeVisible()
    await expect(page.getByTestId('keepassxc-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('lastpass-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('onepassword-import-panel')).not.toBeVisible()

    await keepassXcToggle.click()
    await expect(page.getByTestId('bitwarden-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('keepassxc-import-panel')).toBeVisible()
    await expect(page.getByTestId('lastpass-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('keeper-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('onepassword-import-panel')).not.toBeVisible()

    await lastPassToggle.click()
    await expect(page.getByTestId('bitwarden-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('keepassxc-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('lastpass-import-panel')).toBeVisible()
    await expect(page.getByTestId('keeper-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('onepassword-import-panel')).not.toBeVisible()

    await keeperToggle.click()
    await expect(page.getByTestId('lastpass-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('keeper-import-panel')).toBeVisible()
    await expect(page.getByTestId('onepassword-import-panel')).not.toBeVisible()

    await onePasswordToggle.click()
    await expect(
      page.getByTestId('apple-passwords-import-panel'),
    ).not.toBeVisible()
    await expect(
      page.getByTestId('chrome-passwords-import-panel'),
    ).not.toBeVisible()
    await expect(page.getByTestId('bitwarden-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('keepassxc-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('lastpass-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('keeper-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('onepassword-import-panel')).toBeVisible()

    await chromePasswordsToggle.click()
    await expect(
      page.getByTestId('apple-passwords-import-panel'),
    ).not.toBeVisible()
    await expect(page.getByTestId('bitwarden-import-panel')).not.toBeVisible()
    await expect(page.getByTestId('onepassword-import-panel')).not.toBeVisible()
    await expect(
      page.getByTestId('chrome-passwords-import-panel'),
    ).toBeVisible()

    await googleAuthenticatorToggle.click()
    await expect(
      page.getByTestId('chrome-passwords-import-panel'),
    ).not.toBeVisible()
    await expect(
      page.getByTestId('google-authenticator-import-panel'),
    ).toBeVisible()
    await expect(
      page.getByTestId('google-authenticator-import-submit'),
    ).toBeDisabled()
  })

  test('imports Chrome-family browser logins from CSV', async ({ page }) => {
    const exportCsv = [
      'name,url,username,password,note',
      [
        '"Imported browser account"',
        'https://chrome-import.example/login',
        'chrome-alice',
        'chrome-imported-password',
        '"Imported from Chrome"',
      ].join(','),
    ].join('\n')

    await openPasswordManagerImport(page, 'chrome-passwords')
    await page.getByTestId('chrome-passwords-csv-file').setInputFiles({
      name: 'Chrome Passwords.csv',
      mimeType: 'text/csv',
      buffer: Buffer.from(exportCsv),
    })
    const result = await submitPasswordManagerImport(page, 'chrome-passwords')
    await expect(result).toContainText('Imported 1 logins')

    await openVaultPage(page)
    const loginGroup = page.getByTestId('vault-group-login')
    await expect(loginGroup).toContainText('chrome-alice')

    await openPasswordManagerImport(page, 'chrome-passwords')
    await page.getByTestId('chrome-passwords-csv-file').setInputFiles({
      name: 'Chrome Passwords.csv',
      mimeType: 'text/csv',
      buffer: Buffer.from(exportCsv),
    })
    const duplicate = await submitPasswordManagerImport(
      page,
      'chrome-passwords',
    )
    await expect(duplicate).toContainText('Imported 0 logins')
    await expect(duplicate).toContainText('1 duplicates')
    await openVaultPage(page)
    await expect(loginGroup.getByTestId('secret-row')).toHaveCount(1)
    await expect(loginGroup).toContainText('chrome-alice')
  })

  test('imports Bitwarden logins, passkeys and secure notes from JSON', async ({
    page,
  }) => {
    const passkey = syntheticPasskey()
    const exportJson = JSON.stringify({
      encrypted: false,
      folders: [],
      items: [
        {
          id: 'bitwarden-login-1',
          type: 1,
          name: 'Imported GitHub',
          notes: 'Work account',
          login: {
            username: 'bitwarden-alice',
            password: 'imported-password',
            uris: [{ uri: 'https://github.com/login' }],
            fido2Credentials: [
              {
                credentialId: 'b64.' + passkey.id,
                keyType: 'public-key',
                keyAlgorithm: 'ECDSA',
                keyCurve: 'P-256',
                keyValue: passkey.pkcs8.toString('base64url'),
                rpId: 'example.com',
                rpName: 'Example',
                userHandle: passkey.userHandle,
                userName: 'bitwarden-alice',
                userDisplayName: 'Alice',
                counter: '0',
                discoverable: 'true',
              },
              { rpId: 'incomplete.example.com' },
            ],
          },
        },
        {
          id: 'bitwarden-note-1',
          type: 2,
          name: 'Imported private note',
          notes: 'Imported note body',
          secureNote: { type: 0 },
        },
        {
          id: 'bitwarden-card-1',
          type: 3,
          name: 'Imported card',
          card: {
            cardholderName: 'Ada Lovelace',
            number: '4111111111111111',
            expMonth: '12',
            expYear: '2030',
            code: '123',
          },
        },
        {
          id: 'bitwarden-identity-1',
          type: 4,
          name: 'Skipped identity',
        },
      ],
    })

    await openPasswordManagerImport(page, 'bitwarden')
    await page.getByTestId('bitwarden-json-file').setInputFiles({
      name: 'bitwarden_export.json',
      mimeType: 'application/json',
      buffer: Buffer.from(exportJson),
    })
    const result = await submitPasswordManagerImport(page, 'bitwarden')
    await expect(result).toContainText('Imported 4 records')
    await expectSkippedPasskey(result)

    await openVaultPage(page)
    await expect(page.getByTestId('vault-group-login')).toContainText(
      'bitwarden-alice',
    )
    await expectImportedPasskey(page, passkey.id)
    await expect(page.getByTestId('vault-group-secure-note')).toContainText(
      'Imported private note',
    )
    await openVaultSection(page, VaultSection.PersonalData)
    const creditCardGroup = page.getByTestId('vault-group-credit-card')
    await expect(creditCardGroup).toContainText('Imported card')
    await expect(creditCardGroup).not.toContainText('4111111111111111')
    await expect(creditCardGroup).not.toContainText('123')
    await openVaultSection(page, VaultSection.Secrets)

    await openPasswordManagerImport(page, 'bitwarden')
    await page.getByTestId('bitwarden-json-file').setInputFiles({
      name: 'bitwarden_export.json',
      mimeType: 'application/json',
      buffer: Buffer.from(exportJson),
    })
    const duplicate = await submitPasswordManagerImport(page, 'bitwarden')
    await expect(duplicate).toContainText('Imported 0 records')
    await expect(duplicate).toContainText('4 duplicates')
    await expectSkippedPasskey(duplicate)
    await openVaultPage(page)
    await expect(page.getByTestId('vault-group-passkey')).toHaveCount(1)
  })

  test('imports a 1Password 1PUX archive idempotently', async ({ page }) => {
    const archive = storedZip({
      'export.attributes': JSON.stringify({
        version: 3,
        description: '1Password Unencrypted Export',
        createdAt: 1585333569,
      }),
      'export.data': JSON.stringify({
        accounts: [
          {
            vaults: [
              {
                attrs: { name: 'Personal' },
                items: [
                  {
                    categoryUuid: '001',
                    state: 'active',
                    overview: {
                      title: 'Imported 1Password login',
                      url: 'https://1password.example/login',
                      urls: [],
                      tags: ['migration'],
                    },
                    details: {
                      loginFields: [
                        {
                          value: 'onepassword-alice',
                          name: 'username',
                          fieldType: 'T',
                          designation: 'username',
                        },
                        {
                          value: 'onepassword-secret',
                          name: 'password',
                          fieldType: 'P',
                          designation: 'password',
                        },
                      ],
                      notesPlain: 'Imported from 1Password',
                      sections: [],
                    },
                  },
                  {
                    categoryUuid: '003',
                    state: 'active',
                    overview: { title: 'Imported 1Password note' },
                    details: {
                      notesPlain: 'Private note body',
                      sections: [],
                    },
                  },
                  {
                    categoryUuid: '002',
                    overview: { title: 'Skipped card' },
                  },
                ],
              },
            ],
          },
        ],
      }),
    })

    await openPasswordManagerImport(page, 'onepassword')
    await page.getByTestId('onepassword-pux-file').setInputFiles({
      name: 'account.1pux',
      mimeType: 'application/zip',
      buffer: archive,
    })
    await page.getByTestId('onepassword-import-submit').click()
    await expect(page.getByTestId('onepassword-import-result')).toContainText(
      'Imported 2 records',
    )
    await expect(page.getByTestId('onepassword-import-result')).toContainText(
      '1 unsupported',
    )

    await openVaultPage(page)
    await expect(page.getByTestId('vault-group-login')).toContainText(
      'onepassword-alice',
    )
    await expect(page.getByTestId('vault-group-secure-note')).toContainText(
      'Imported 1Password note',
    )

    await openPasswordManagerImport(page, 'onepassword')
    await page.getByTestId('onepassword-pux-file').setInputFiles({
      name: 'account.1pux',
      mimeType: 'application/zip',
      buffer: archive,
    })
    await page.getByTestId('onepassword-import-submit').click()
    await expect(page.getByTestId('onepassword-import-result')).toContainText(
      'Imported 0 records',
    )
    await expect(page.getByTestId('onepassword-import-result')).toContainText(
      '2 duplicates',
    )
  })

  test('enriches matching imports and keeps different passwords', async ({
    page,
  }) => {
    const bitwardenExport = JSON.stringify({
      encrypted: false,
      folders: [],
      items: [
        {
          id: 'shared-login',
          type: 1,
          name: 'Shared login',
          notes: 'Meaningful note',
          fields: [{ name: 'source', value: 'Bitwarden' }],
          login: {
            username: 'shared-alice',
            password: 'shared-secret',
            uris: [{ uri: 'https://shared.example/login' }],
          },
        },
      ],
    })
    const onePasswordArchive = (password: string) =>
      storedZip({
        'export.attributes': JSON.stringify({
          version: 3,
          description: '1Password Unencrypted Export',
        }),
        'export.data': JSON.stringify({
          accounts: [
            {
              vaults: [
                {
                  attrs: { name: 'Personal' },
                  items: [
                    {
                      categoryUuid: '001',
                      state: 'active',
                      overview: {
                        title: 'Shared login',
                        url: 'https://shared.example/login',
                        tags: ['1password'],
                      },
                      details: {
                        loginFields: [
                          {
                            value: 'shared-alice',
                            designation: 'username',
                          },
                          {
                            value: password,
                            designation: 'password',
                            fieldType: 'P',
                          },
                        ],
                        notesPlain: 'Meaningful note',
                        sections: [],
                      },
                    },
                  ],
                },
              ],
            },
          ],
        }),
      })

    await openPasswordManagerImport(page, 'bitwarden')
    await page.getByTestId('bitwarden-json-file').setInputFiles({
      name: 'bitwarden_export.json',
      mimeType: 'application/json',
      buffer: Buffer.from(bitwardenExport),
    })
    await page.getByTestId('bitwarden-import-submit').click()
    await expect(page.getByTestId('bitwarden-import-result')).toContainText(
      'Imported 1 records',
    )

    await openPasswordManagerImport(page, 'onepassword')
    await page.getByTestId('onepassword-pux-file').setInputFiles({
      name: 'account.1pux',
      mimeType: 'application/zip',
      buffer: onePasswordArchive('shared-secret'),
    })
    await page.getByTestId('onepassword-import-submit').click()
    await expect(page.getByTestId('onepassword-import-result')).toContainText(
      'Imported 1 records',
    )

    await openVaultPage(page)
    let rows = page
      .getByTestId('secret-row')
      .filter({ hasText: 'shared-alice' })
    await expect(rows).toHaveCount(1)
    await revealSecretInRow(rows.first())
    await expect(rows.first()).toContainText('field.source: Bitwarden')
    await expect(rows.first()).toContainText('tags: 1password')

    await openPasswordManagerImport(page, 'onepassword')
    await page.getByTestId('onepassword-pux-file').setInputFiles({
      name: 'account.1pux',
      mimeType: 'application/zip',
      buffer: onePasswordArchive('rotated-secret'),
    })
    await page.getByTestId('onepassword-import-submit').click()
    await expect(page.getByTestId('onepassword-import-result')).toContainText(
      'Imported 1 records',
    )
    await openVaultPage(page)
    rows = page.getByTestId('secret-row').filter({ hasText: 'shared-alice' })
    await expect(rows).toHaveCount(2)
  })

  test('imports LastPass logins and secure notes from CSV idempotently', async ({
    page,
  }) => {
    const exportCsv = [
      'url,username,password,extra,name,grouping,fav',
      'https://lastpass.example/login,lastpass-alice,lastpass-secret,"Recovery codes, elsewhere",Imported LastPass login,Work,1',
      'http://sn,,,"# LastPass note\n\nKeep offline",Imported LastPass note,Personal,0',
    ].join('\n')

    await openPasswordManagerImport(page, 'lastpass')
    await page.getByTestId('lastpass-csv-file').setInputFiles({
      name: 'lastpass_export.csv',
      mimeType: 'text/csv',
      buffer: Buffer.from(exportCsv),
    })
    await page.getByTestId('lastpass-import-submit').click()
    await expect(page.getByTestId('lastpass-import-result')).toContainText(
      'Imported 2 records',
    )

    await openVaultPage(page)
    await expect(page.getByTestId('vault-group-login')).toContainText(
      'lastpass-alice',
    )
    await expect(page.getByTestId('vault-group-secure-note')).toContainText(
      'Imported LastPass note',
    )

    await openPasswordManagerImport(page, 'lastpass')
    await page.getByTestId('lastpass-csv-file').setInputFiles({
      name: 'lastpass_export.csv',
      mimeType: 'text/csv',
      buffer: Buffer.from(exportCsv),
    })
    await page.getByTestId('lastpass-import-submit').click()
    await expect(page.getByTestId('lastpass-import-result')).toContainText(
      'Imported 0 records',
    )
    await expect(page.getByTestId('lastpass-import-result')).toContainText(
      '2 duplicates',
    )
  })

  test('imports Proton Pass logins, passkeys and secure notes idempotently', async ({
    page,
  }) => {
    const archive = storedZip({
      'Proton Pass/data.json': JSON.stringify({
        userId: 'user',
        version: '1.32.0',
        vaults: {
          work: {
            name: 'Work',
            items: [
              {
                data: {
                  metadata: {
                    name: 'Imported Proton login',
                    note: 'Recovery codes elsewhere',
                  },
                  extraFields: [
                    {
                      fieldName: 'PIN',
                      type: 'hidden',
                      data: { content: '1234' },
                    },
                  ],
                  type: 'login',
                  content: {
                    itemEmail: 'proton-alice@example.com',
                    itemUsername: 'proton-alice',
                    password: 'proton-secret',
                    urls: ['https://proton-pass.example/login'],
                    totpUri: 'otpauth://totp/example',
                    // Synthetic nested MessagePack with the public P-256 generator (scalar 1).
                    passkeys: [
                      protonPasskey,
                      { rpId: 'incomplete.example.com' },
                    ],
                  },
                },
                state: 1,
                pinned: true,
                files: [],
              },
              {
                data: {
                  metadata: {
                    name: 'Imported Proton note',
                    note: 'Private note body',
                  },
                  extraFields: [],
                  type: 'note',
                  content: {},
                },
                state: 1,
              },
              {
                data: {
                  metadata: { name: 'Imported Proton card', note: '' },
                  extraFields: [],
                  type: 'creditCard',
                  content: {
                    cardholderName: 'Ada Lovelace',
                    number: '4111111111111111',
                    expirationDate: '2030-12',
                    verificationNumber: '123',
                  },
                },
                state: 1,
              },
              {
                data: {
                  metadata: { name: 'Skipped alias', note: '' },
                  extraFields: [],
                  type: 'alias',
                  content: {},
                },
                state: 1,
              },
            ],
          },
        },
      }),
    })

    await openPasswordManagerImport(page, 'proton-pass')
    await page.getByTestId('proton-pass-export-file').setInputFiles({
      name: 'Proton Pass_export.zip',
      mimeType: 'application/zip',
      buffer: archive,
    })
    const result = await submitPasswordManagerImport(page, 'proton-pass')
    await expect(result).toContainText('Imported 4 records')
    await expectSkippedPasskey(result)

    await openVaultPage(page)
    await expect(page.getByTestId('vault-group-login')).toContainText(
      'proton-alice',
    )
    await expectImportedPasskey(
      page,
      Buffer.from(protonPasskey.credentialId, 'base64').toString('base64url'),
    )
    await expect(page.getByTestId('vault-group-secure-note')).toContainText(
      'Imported Proton note',
    )
    await openVaultSection(page, VaultSection.PersonalData)
    const creditCardGroup = page.getByTestId('vault-group-credit-card')
    await expect(creditCardGroup).toContainText('Imported Proton card')
    await expect(creditCardGroup).not.toContainText('4111111111111111')
    await expect(creditCardGroup).not.toContainText('123')
    await openVaultSection(page, VaultSection.Secrets)

    await openPasswordManagerImport(page, 'proton-pass')
    await page.getByTestId('proton-pass-export-file').setInputFiles({
      name: 'Proton Pass_export.zip',
      mimeType: 'application/zip',
      buffer: archive,
    })
    const duplicate = await submitPasswordManagerImport(page, 'proton-pass')
    await expect(duplicate).toContainText('Imported 0 records')
    await expect(duplicate).toContainText('4 duplicates')
    await expectSkippedPasskey(duplicate)
    await openVaultPage(page)
    await expect(page.getByTestId('vault-group-passkey')).toHaveCount(1)
  })

  test('imports a password-protected encrypted Bitwarden JSON export', async ({
    page,
  }) => {
    const encryptedExport = readFileSync(
      new URL(
        '../../../nook-platform/nook-core/src/secrets/fixtures/bitwarden_encrypted_pbkdf2.json',
        import.meta.url,
      ),
    )

    await openPasswordManagerImport(page, 'bitwarden')
    await page.getByTestId('bitwarden-json-file').setInputFiles({
      name: 'bitwarden_encrypted_export.json',
      mimeType: 'application/json',
      buffer: encryptedExport,
    })
    await page
      .getByTestId('bitwarden-export-password')
      .fill('correct horse battery staple')
    await page.getByTestId('bitwarden-import-submit').click()

    await expect(page.getByTestId('bitwarden-import-result')).toContainText(
      'Imported 2 records',
    )
    await expect(page.getByTestId('bitwarden-export-password')).toHaveValue('')
  })

  test('imports 1,300 Bitwarden logins without hanging', async ({ page }) => {
    test.setTimeout(60_000)
    const items = Array.from({ length: 1_300 }, (_, index) => ({
      type: 1,
      name: `Bulk login ${index}`,
      notes: '',
      login: {
        username: `bulk-user-${index}`,
        password: `bulk-password-${index}`,
        uris: [{ uri: `https://bulk-${index}.example` }],
        fido2Credentials: [],
      },
    }))
    const exportJson = JSON.stringify({
      encrypted: false,
      folders: [],
      items,
    })

    await openPasswordManagerImport(page, 'bitwarden')
    await page.getByTestId('bitwarden-json-file').setInputFiles({
      name: 'bitwarden_large_export.json',
      mimeType: 'application/json',
      buffer: Buffer.from(exportJson),
    })
    const started = Date.now()
    await page.getByTestId('bitwarden-import-submit').click({ timeout: 30_000 })
    await expect(page.getByTestId('bitwarden-import-progress')).toContainText(
      'Import in progress',
    )
    await expect(page.getByTestId('bitwarden-json-file')).toBeDisabled()
    await expect(page.getByTestId('bitwarden-import-result')).toContainText(
      'Imported 1300 records',
      { timeout: 30_000 },
    )
    expect(Date.now() - started).toBeLessThan(30_000)

    await openVaultPage(page)
    await expect(page.getByTestId('secret-row')).toHaveCount(50)
    await expect(page.getByTestId('secret-pagination')).toBeVisible()
    await expect(page.getByText('Page 1 of 26')).toBeVisible()

    await page.getByTestId('secret-page-next').click()
    await expect(page.getByText('Page 2 of 26')).toBeVisible()
    await expect(page.getByTestId('secret-row')).toHaveCount(50)

    await page.getByTestId('search-secrets').fill('bulk-user-1299')
    // Imported ids are random, so page 2 can already show this row; wait for
    // the search page itself rather than the row.
    await expect(page.getByTestId('secret-pagination')).toHaveCount(0, {
      timeout: 30_000,
    })
    await expect(page.getByTestId('secret-row')).toHaveCount(1)
    await expect(
      page.getByTestId('secret-row').filter({ hasText: 'bulk-user-1299' }),
    ).toBeVisible()
  })

  test('decrypts paginated credentials only for reveal or secret copy', async ({
    page,
  }) => {
    await disableVaultIdleLock(page)
    const items = Array.from({ length: 55 }, (_, index) => ({
      type: 1,
      name: `Demand login ${index}`,
      notes: `private-note-${index}`,
      login: {
        username: `demand-user-${index}`,
        password: `demand-password-${index}`,
        uris: [{ uri: `https://demand-${index}.example` }],
        fido2Credentials: [],
      },
    }))

    await openPasswordManagerImport(page, 'bitwarden')
    await page.getByTestId('bitwarden-json-file').setInputFiles({
      name: 'bitwarden_demand_decrypt.json',
      mimeType: 'application/json',
      buffer: Buffer.from(
        JSON.stringify({ encrypted: false, folders: [], items }),
      ),
    })
    const result = await submitPasswordManagerImport(page, 'bitwarden')
    await expect(result).toContainText('Imported 55 records')
    await openVaultPage(page)

    const decryptLogCount = async () => {
      await flushNookLogPersistQueue(page)
      return (await readPersistedAppLogs(page, 1000)).filter((entry) =>
        entry.message.includes('secret plaintext exposed on demand'),
      ).length
    }

    const beforeNavigation = await decryptLogCount()
    await page.getByTestId('secret-page-next').click()
    await expect(page.getByText('Page 2 of 2')).toBeVisible()
    await expect(page.getByTestId('secret-row')).toHaveCount(5)
    await expect(page.getByTestId('secret-page-next')).toBeDisabled()
    await expect(page.getByTestId('secret-page-previous')).toBeEnabled()
    await page.getByTestId('search-secrets').fill('demand-user-54')
    await expect(page.getByTestId('secret-row')).toHaveCount(1)
    await expect(page.getByTestId('secret-pagination')).not.toBeVisible()
    const row = page
      .getByTestId('secret-row')
      .filter({ hasText: 'demand-user-54' })
    await expect(row).toBeVisible()
    await expect.poll(decryptLogCount).toBe(beforeNavigation)

    // The search catalog that answered that query is stored only as
    // AGE-armored buckets; no username reaches IndexedDB in plaintext.
    const searchRows = await storedSearchRows(page)
    expect(searchRows.length).toBeGreaterThan(0)
    for (const { key, value } of searchRows) {
      expect(key).toMatch(/^secret_search_v2:/)
      expect(value).toContain('-----BEGIN AGE ENCRYPTED FILE-----')
      expect(value).not.toContain('demand-user-54')
    }

    await row.getByTestId('secret-row-toggle').click()
    await expect(row.getByTestId('revealed-secret')).toContainText('••••')
    await expect(row).not.toContainText('demand-password-54')
    await expect(row).not.toContainText('private-note-54')

    await row.getByTestId('reveal-secret-btn').click()
    await expect(row.getByTestId('revealed-secret')).toContainText(
      'demand-password-54',
    )
    await expect(row).toContainText('private-note-54')
    await expect.poll(decryptLogCount).toBe(beforeNavigation + 1)

    await row.getByTestId('reveal-secret-btn').click()
    await expect(row).not.toContainText('demand-password-54')
    await expect(row).not.toContainText('private-note-54')
    await expect.poll(decryptLogCount).toBe(beforeNavigation + 1)

    await row.getByRole('button', { name: 'Copy secret' }).click()
    await expect
      .poll(() => page.evaluate(() => navigator.clipboard.readText()))
      .toBe('demand-password-54')
    await expect(row).not.toContainText('demand-password-54')
    await expect.poll(decryptLogCount).toBe(beforeNavigation + 2)

    await row.getByRole('button', { name: 'Copy username' }).click()
    await expect
      .poll(() => page.evaluate(() => navigator.clipboard.readText()))
      .toBe('demand-user-54')
    await expect.poll(decryptLogCount).toBe(beforeNavigation + 2)
  })
})
