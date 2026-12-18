import { execFileSync } from 'node:child_process'
import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { extname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { expect, test, type Page } from '@playwright/test'
import { ENROLLMENT_UNLOCK_TIMEOUT_MS } from './environment'
import { answerPasskeyPrompt } from './vault-setup'
import { openVaultPage } from './workspace-navigation'
import { VaultWorkspace } from './vault-workspace'

/** v3.0.1 goes straight from passkey enrollment to the storage choice. */
export async function createHistoricalSimpleVault(page: Page): Promise<void> {
  const workspace = VaultWorkspace.simpleV301
  const timeout = ENROLLMENT_UNLOCK_TIMEOUT_MS
  await page.locator(workspace.selectors.firstRun).click({ timeout })
  await expect(page.getByTestId('first-run-protect-step')).toBeVisible({
    timeout,
  })
  await answerPasskeyPrompt(page)
  await expect(page.getByTestId('first-run-storage-step')).toBeVisible({
    timeout,
  })
  await createArchivedLocalVault(page, 'Historical Simple vault')
}

/** The published bundles name the vault before creation. They do not
 * expose the current application's test runtime or rename workflow. */
export async function createArchivedLocalVault(
  page: Page,
  name: string,
): Promise<void> {
  const workspace = VaultWorkspace.simpleV301
  const wait = { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS }
  await page.getByTestId('setup-open-vault').click(wait)
  const form = page.getByTestId('first-run-vault-step')
  await expect(form).toBeVisible(wait)
  await form.getByTestId('login-vault-name-input').fill(name, wait)
  const submit = form.getByTestId('login-create-device-vault-btn')
  await submit.click(wait)
  await submit.and(page.locator(':disabled')).waitFor({
    state: 'hidden',
    timeout: 0,
  })
  await expect(page.locator(workspace.openRow)).toBeVisible(wait)
  await openVaultPage(page, workspace)
}

/** Mount the published baseline on its original same-origin path using native WebAuthn. */
export const baselineTest = test.extend({
  page: async ({ page }, use) => {
    const artifact = fileURLToPath(
      new URL(
        '../../../../../infra/release-history/v3.0.1/simple-site.tar.gz',
        import.meta.url,
      ),
    )
    const directory = await mkdtemp(join(tmpdir(), 'nook-v3.0.1-'))
    try {
      execFileSync('tar', ['-xzf', artifact, '-C', directory])
      await page.route('**/simple/**', (route) => {
        const pathname = new URL(route.request().url()).pathname
        const resource = pathname.slice('/simple/'.length) || 'index.html'
        const path = join(
          directory,
          extname(resource) ? resource : resource + '.html',
        )
        return route.fulfill({ path })
      })
      await use(page)
    } finally {
      await rm(directory, { recursive: true, force: true })
    }
  },
})

/** Use the deployment generator and the archived Simple artifact together. */
export const catalogTest = baselineTest.extend({
  page: async ({ page }, use) => {
    const repository = fileURLToPath(
      new URL('../../../../../', import.meta.url),
    )
    const directory = await mkdtemp(join(tmpdir(), 'nook-release-list-'))
    try {
      execFileSync(
        'bun',
        ['.github/scripts/ci-main-release-catalog.ts', directory],
        {
          cwd: repository,
        },
      )
      await page.route('**/releases/index.json', (route) =>
        route.fulfill({ path: join(directory, 'index.json') }),
      )
      await use(page)
    } finally {
      await rm(directory, { recursive: true, force: true })
    }
  },
})
