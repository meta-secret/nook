import { readFileSync } from 'node:fs'
import enLocale from '../../../nook-platform/nook-app-common/locales/en.json' with { type: 'json' }
import { expect, test } from './fixtures'
import {
  connectLocalVault,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  mockBip39Wordlist,
  openPasswordManagerImport,
  openVaultPage,
  storedZip,
  submitPasswordManagerImport,
} from './helpers'

// Shared synthetic Rust fixtures. Only ciphertext goes into the file picker.
function protonPayload() {
  return readFileSync(
    new URL(
      '../../../nook-platform/nook-core/src/secrets/fixtures/proton_encrypted_synthetic.pgp',
      import.meta.url,
    ),
  )
}

function kdbxPayload() {
  return readFileSync(
    new URL(
      '../../../nook-platform/nook-core/tests/fixtures/password-migration.kdbx',
      import.meta.url,
    ),
  )
}

const proton = {
  provider: 'proton-pass',
  field: 'proton-pass-export-file',
  password: 'nook-synthetic',
  login: 'encrypted-proton-synthetic@example.com',
  unit: 'records',
} as const

const examples = [
  {
    ...proton,
    name: 'data.pgp',
    mimeType: 'application/pgp-encrypted',
    payload: protonPayload,
  },
  {
    ...proton,
    name: 'Proton Pass.zip',
    mimeType: 'application/zip',
    payload: () =>
      storedZip({ 'Proton Pass/data.pgp': protonPayload().toString('ascii') }),
  },
  ...(['keepassxc', 'keeper'] as const).map((provider) => ({
    provider,
    field: `${provider}-csv-file`,
    password: 'synthetic-migration',
    login: 'demo-user',
    unit: 'items',
    name: 'password-migration.kdbx',
    mimeType: 'application/octet-stream',
    payload: kdbxPayload,
  })),
]

for (const example of examples) {
  const { provider, name, mimeType } = example
  test(`${provider} imports encrypted ${name} only after successful decryption`, async ({
    page,
  }) => {
    await mockBip39Wordlist(page)
    await connectLocalVault(page)
    // Keep only a flag. Library diagnostics can include decryption details.
    let openPgpDebug = false
    page.on('console', (message) => {
      if (message.text().includes('[OpenPGP.js debug]')) openPgpDebug = true
    })
    const file = page.getByTestId(example.field)
    const password = page.getByTestId(`${provider}-export-password`)
    const submit = page.getByTestId(`${provider}-import-submit`)
    const error = page.getByTestId(`${provider}-import-error`)
    const buffer = example.payload()
    const upload = { name, mimeType, buffer }

    await openPasswordManagerImport(page, provider)
    await file.setInputFiles(upload)
    await expect(password).toHaveAttribute('type', 'password')
    await submit.click()
    await expect(error).toHaveText(enLocale.password_import.password_required, {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })

    // Observe the first paint after the click. Polling from Playwright can miss
    // the entire progress state while WASM holds the browser's main thread.
    await password.fill('wrong-test-password')
    const frame = await submit.evaluateHandle((button) => ({
      busy: new Promise<boolean>((resolve) => {
        button.addEventListener(
          'click',
          () => {
            requestAnimationFrame(() => {
              const progress = button
                .closest('[data-testid$="-import-panel"]')
                ?.querySelector('[role="progressbar"]')
              resolve(
                button.matches(':disabled') &&
                  !!progress?.getClientRects().length,
              )
            })
          },
          { once: true },
        )
      }),
    }))
    await submit.click()
    expect(await frame.evaluate((sample) => sample.busy)).toBe(true)
    await frame.dispose()
    await expect(error).toHaveText(enLocale.password_import.invalid_password, {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(password).toHaveValue('')
    await openVaultPage(page)
    await expect(page.getByTestId('vault-empty-search')).toBeVisible()

    await openPasswordManagerImport(page, provider)
    await file.setInputFiles({
      ...upload,
      buffer: buffer.subarray(0, buffer.length / 2),
    })
    await password.fill(example.password)
    await submit.click()
    await expect(error).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(password).toHaveValue('')
    await expect(page.getByTestId(`${provider}-import-result`)).toHaveCount(0)
    await openVaultPage(page)
    await expect(page.getByTestId('vault-empty-search')).toBeVisible()
    await openPasswordManagerImport(page, provider)
    await file.setInputFiles(upload)
    await password.fill(example.password)
    const result = await submitPasswordManagerImport(page, provider)
    await expect(result).toContainText(`Imported 2 ${example.unit}`)
    await expect(password).toHaveValue('')
    await openVaultPage(page)
    await expect(page.getByTestId('vault-group-login')).toContainText(
      example.login,
    )
    if (provider === 'proton-pass') {
      await expect(page.getByTestId('vault-group-passkey')).toHaveCount(1)
    } else {
      await expect(page.getByTestId('vault-group-secure-note')).toContainText(
        'Migration note',
      )
    }

    await openPasswordManagerImport(page, provider)
    await file.setInputFiles(upload)
    await password.fill(example.password)
    const duplicate = await submitPasswordManagerImport(page, provider)
    await expect(duplicate).toContainText(`Imported 0 ${example.unit}`)
    await expect(duplicate).toContainText('2 duplicates')
    await openVaultPage(page)
    await expect(page.getByTestId('secret-row-toggle')).toHaveCount(2)
    expect(openPgpDebug).toBe(false)
  })
}
