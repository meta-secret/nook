import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, test, type Page, type Route } from '@playwright/test'
import { Effect } from 'effect'
import { ENROLLMENT_UNLOCK_TIMEOUT_MS } from './helpers/environment'
import { createArchivedLocalVault } from './helpers/historical-simple-release'
import { countCommittedGenerationLocators } from './helpers/historical-storage'
import { createAuthenticator } from './helpers/native-passkey'
import { revealSecretValue } from './helpers/secret-operations'
import {
  disableLoginAutoUnlock,
  unlockVaultOnLogin,
} from './helpers/settings-auth'
import { waitForVaultAppMount } from './helpers/vault-runtime'
import { answerPasskeyPrompt, expectStorageChoice } from './helpers/vault-setup'
import { VaultWorkspace } from './helpers/vault-workspace'

class SimpleV360 {
  // Published sourceSha256 from https://simple.nokey.sh/releases/index.json.
  private static readonly digest =
    'b1e0677b6386dbdd70d32d913afc6ff180cae53c0f1f8927d8e8cc5b44d8a6fb'
  private static readonly asset =
    'https://github.com/meta-secret/nook/releases/download/v3.6.0/nook-simple-site.tar.gz'
  private static readonly mount = '/releases/v3.6.0/'
  private static readonly build = {
    version: '3.6.0',
    tag: 'v3.6.0',
    commit: '4eef8cd876feb698051a5681dd010a56da810c57',
  }
  static readonly capture: Parameters<typeof test.use>[0] = {
    trace: 'off',
    screenshot: 'off',
    video: 'off',
  }

  constructor(private readonly page: Page) {}

  install = Effect.fnUntraced(function* (this: SimpleV360, origin: URL) {
    const download: RequestInit = { signal: AbortSignal.timeout(120_000) }
    const response = yield* Effect.promise(() =>
      fetch(SimpleV360.asset, download),
    )
    expect(response.status).toBe(200)
    const bytes = yield* Effect.promise(() => response.arrayBuffer())
    const input = Buffer.from(bytes)
    expect(createHash('sha256').update(input).digest('hex')).toBe(
      SimpleV360.digest,
    )

    const cleanup = { recursive: true, force: true }
    const directory = yield* Effect.acquireRelease(
      Effect.promise(() => mkdtemp(join(tmpdir(), 'nook-simple-v360-'))),
      (path) => Effect.promise(() => rm(path, cleanup)),
    )
    const extraction = ['-xzf', '-', '-C', directory]
    const options = { input }
    execFileSync('tar', extraction, options)
    const release = new URL(SimpleV360.mount, origin)
    yield* Effect.promise(() =>
      this.page.route(release.href + '**', (route) => {
        const request: ArchivedRequest = { route, directory }
        return this.serve(request)
      }),
    )
    return release
  })

  private serve({ route, directory }: ArchivedRequest) {
    const url = new URL(route.request().url())
    const file = url.pathname.slice(SimpleV360.mount.length)
    const resource = { path: join(directory, file.replace(/^$/, 'index.html')) }
    return route.fulfill(resource)
  }

  open(release: URL) {
    return Effect.promise(async () => {
      await this.page.goto(release.href)
      await expect(
        this.page.locator('meta[name="nook-app-kind"]'),
      ).toHaveAttribute('content', 'simple')
      await expect(this.page.locator('#nook-release-build')).toHaveJSProperty(
        'textContent',
        JSON.stringify(SimpleV360.build),
      )
    })
  }
}

interface ArchivedRequest {
  readonly route: Route
  readonly directory: string
}

class MigrationVault {
  private static readonly label = 'API key saved in Simple v3.6.0'
  private static readonly wait = { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS }
  private static readonly original = VaultWorkspace.simpleV301

  constructor(private readonly page: Page) {}

  enroll() {
    const page = this.page
    return Effect.promise(async () => {
      await page
        .locator(MigrationVault.original.selectors.firstRun)
        .click(MigrationVault.wait)
      await expect(page.getByTestId('first-run-protect-step')).toBeVisible(
        MigrationVault.wait,
      )
      await answerPasskeyPrompt(page)
      // The v3.6.0 release offers the extension before storage.
      await expect(page.getByTestId('first-run-extension-step')).toBeVisible(
        MigrationVault.wait,
      )
      await page.getByTestId('setup-extension-continue').click()
      await expectStorageChoice(page)
      await createArchivedLocalVault(page, 'Migration vault')
      await page.getByTestId('add-secret-btn').click(MigrationVault.wait)
      await page.getByTestId('item-type-api-key').click()
      await page.getByTestId('secret-label').fill(MigrationVault.label)
      // Generate inside the form so Playwright never records a fill step with the value.
      const value = await page
        .getByTestId('secret-value')
        .evaluate((field: HTMLTextAreaElement) => {
          field.value = crypto.randomUUID()
          const event: EventInit = { bubbles: true }
          field.dispatchEvent(new Event('input', event))
          return field.value
        })
      await page.getByTestId('save-secret-btn').click(MigrationVault.wait)
      await expect(page.getByTestId('add-secret-panel')).toBeHidden(
        MigrationVault.wait,
      )
      expect(
        (await revealSecretValue(page, MigrationVault.label)) === value,
      ).toBe(true)
      await disableLoginAutoUnlock(page)
      return value
    })
  }

  consent() {
    const page = this.page
    return Effect.promise(async () => {
      const gate = page.getByTestId('vault-migration-gate')
      const postpone = { name: 'Not now' }
      const accept = { name: 'Create upgraded copy' }
      await expect(gate).toBeVisible(MigrationVault.wait)
      expect(await countCommittedGenerationLocators(page)).toBe(0)
      await gate.getByRole('button', postpone).click()
      await expect(gate.getByRole('status')).toContainText('Upgrade postponed')
      expect(await countCommittedGenerationLocators(page)).toBe(0)
      await page.reload()
      await expect(gate).toBeVisible(MigrationVault.wait)
      expect(await countCommittedGenerationLocators(page)).toBe(0)
      await gate.getByRole('button', accept).click()
    })
  }

  verify({ workspace, value }: VaultCheck) {
    const page = this.page
    return Effect.promise(async () => {
      await waitForVaultAppMount(page)
      await expect(page.getByTestId('vault-migration-gate')).toHaveCount(0)
      const login = { workspace }
      await unlockVaultOnLogin(page, login)
      expect(
        (await revealSecretValue(page, MigrationVault.label)) === value,
      ).toBe(true)
      expect(await countCommittedGenerationLocators(page)).toBe(1)
      await disableLoginAutoUnlock(page)
    })
  }
}

interface VaultCheck {
  readonly workspace: VaultWorkspace
  readonly value: string
}

test.use(SimpleV360.capture)
test('upgrades a published Simple v3.6.0 vault only after consent and reopens both copies with the same passkey', async ({
  page,
  baseURL,
}) => {
  test.skip(test.info().project.name !== 'simple-isolation', 'Simple storage')
  test.slow()
  const latest = new URL('/', baseURL)
  latest.hostname = 'localhost'
  const archive = new SimpleV360(page)
  const vault = new MigrationVault(page)
  const authenticator = await createAuthenticator(page)
  let assertions = 0
  authenticator.session.on('WebAuthn.credentialAsserted', () => {
    assertions += 1
  })
  const migration = Effect.gen(function* () {
    const release = yield* archive.install(latest)
    yield* archive.open(release)
    const value = yield* vault.enroll()
    expect(authenticator.registrations()).toBe(1)
    const upgraded: VaultCheck = { value, workspace: VaultWorkspace.current }
    const original: VaultCheck = { value, workspace: VaultWorkspace.simpleV301 }
    const beforeUpgrade = assertions
    yield* Effect.promise(() => page.goto(latest.href))
    yield* vault.consent()
    yield* vault.verify(upgraded)
    expect(assertions).toBeGreaterThan(beforeUpgrade)
    const beforeReload = assertions
    yield* Effect.promise(() => page.reload())
    yield* vault.verify(upgraded)
    expect(assertions).toBeGreaterThan(beforeReload)
    const beforeOriginal = assertions
    yield* archive.open(release)
    yield* vault.verify(original)
    expect(assertions).toBeGreaterThan(beforeOriginal)
    expect(authenticator.registrations()).toBe(1)
  })
  try {
    await Effect.runPromise(Effect.scoped(migration))
  } finally {
    // Keep the revealed field out of Playwright's failure context.
    await page.close()
  }
})
