import { readFile } from 'node:fs/promises'
import { expect, test, type Page } from '@playwright/test'
import { Effect } from 'effect'
import { openPasswordManagerImport } from '../../nook-web-app/e2e/helpers/password-import'
import {
  revealSecretInRow,
  unlockVaultOnLogin,
} from '../../nook-web-app/e2e/helpers/settings-auth'
import { openVaultPage } from '../../nook-web-app/e2e/helpers/workspace-navigation'
import {
  fixtureAccount,
  mockOffscreenBitwarden,
} from './helpers/bitwarden-cloud-fixture'
import { isHostedSmoke } from './helpers/extension-smoke-runtime'
import { launchPairedPinExtension } from './helpers/paired-pin-extension'

const encryptedSyncFixture = new URL(
  '../../../nook-platform/nook-integrations/src/bitwarden/fixtures/bitwarden_direct_sync.json',
  import.meta.url,
)

async function fillSourceCredentials(
  page: Page,
  clientId = fixtureAccount.clientId,
): Promise<void> {
  await page.getByTestId('bitwarden-cloud-client-id').fill(clientId)
  await page
    .getByTestId('bitwarden-cloud-client-secret')
    .fill(fixtureAccount.clientSecret)
  await page
    .getByTestId('bitwarden-cloud-master-password')
    .fill(fixtureAccount.masterPassword)
}

type Fixture = Awaited<ReturnType<typeof mockOffscreenBitwarden>>

/** Report only the terminal surface and provider stages. No messages, form
 * values, response bodies or page text enter the assertion diagnostic. */
async function expectImport(page: Page, provider: Fixture, expected: string) {
  const result = page.getByTestId('bitwarden-cloud-result')
  const rejected = page.getByTestId('bitwarden-cloud-error')
  const locked = page.getByTestId('bitwarden-cloud-session-ended')
  await expect
    .poll(
      async () => {
        if (await locked.isVisible())
          return { outcome: 'session-ended', ...stages() }
        if (await rejected.isVisible())
          return { outcome: 'rejected', ...stages() }
        if (
          await result
            .and(page.locator('[data-imported="' + expected + '"]'))
            .isVisible()
        )
          return { outcome: 'imported' }
        return { outcome: 'pending', ...stages() }
      },
      { timeout: 20_000 },
    )
    .toEqual({ outcome: 'imported' })
  return result

  function stages() {
    return {
      completed: provider.requests,
      rejectedRequests: provider.rejectedRequests,
    }
  }
}

test('imports a personal Bitwarden login into a paired vault and skips it on retry', async ({
  browserName,
}, testInfo) => {
  test.skip(browserName !== 'chromium', 'Chrome extensions require Chromium')
  test.skip(
    isHostedSmoke,
    'Uses the packaged extension and synthetic cloud fixture',
  )
  testInfo.setTimeout(180_000)
  const pairedContext = Effect.tryPromise(() =>
    launchPairedPinExtension(testInfo, {
      vaultName: 'Import destination',
      chromiumArgs: [
        '--host-resolver-rules=MAP *.bitwarden.com ~NOTFOUND,MAP *.bitwarden.eu ~NOTFOUND',
      ],
    }),
  )
  const scenario = Effect.acquireUseRelease(
    pairedContext,
    (paired) =>
      Effect.gen(function* () {
        const { context, extensionId, vaultPage, userDataDir, vaultName } =
          paired
        const mock = Effect.tryPromise(async () =>
          mockOffscreenBitwarden({
            userDataDir,
            extensionId,
            encryptedSync: await readFile(encryptedSyncFixture, 'utf8'),
          }),
        )
        yield* Effect.acquireUseRelease(
          mock,
          (provider) =>
            Effect.tryPromise(async () => {
              await openPasswordManagerImport(vaultPage, 'bitwarden')
              const [popup] = await Promise.all([
                context.waitForEvent('page'),
                vaultPage.getByTestId('bitwarden-cloud-open').click(),
              ])
              await expect(popup).toHaveURL(
                'chrome-extension://' +
                  extensionId +
                  '/popup/index.html?intent=bitwarden-import',
              )
              const submit = popup.getByTestId('bitwarden-cloud-submit')
              const destination = popup.getByTestId(
                'bitwarden-cloud-destination',
              )
              await expect(destination).toContainText(vaultName)
              await expect(
                popup.getByRole('radio', { name: vaultName }),
              ).toHaveCount(0)
              await expect(
                popup.getByTestId('bitwarden-cloud-email'),
              ).toHaveCount(0)
              const keys = popup.getByTestId('bitwarden-cloud-open-keys')
              await popup.getByTestId('bitwarden-cloud-region-eu').check()
              await expect(keys).toHaveAttribute(
                'href',
                'https://vault.bitwarden.eu/#/settings/security/security-keys',
              )
              await popup.getByTestId('bitwarden-cloud-region-us').check()
              await expect(keys).toHaveAttribute(
                'href',
                'https://vault.bitwarden.com/#/settings/security/security-keys',
              )

              // Token succeeds, but sync returns the other account's profile.
              await fillSourceCredentials(popup, fixtureAccount.otherClientId)
              expect(provider.requests).toEqual([])
              await submit.click()
              await expect(
                popup.getByTestId('bitwarden-cloud-error'),
              ).toBeVisible({ timeout: 20_000 })
              const mismatch = ['/connect/token', '/sync']
              expect(provider.requests).toEqual(mismatch)
              expect(provider.rejectedRequests).toBe(0)
              await expect(
                popup.getByTestId('bitwarden-cloud-master-password'),
              ).toHaveValue('')
              await fillSourceCredentials(popup)
              await submit.click()
              const result = await expectImport(popup, provider, '1')
              await expect(
                popup.getByTestId('bitwarden-cloud-master-password'),
              ).toHaveValue('')
              await expect(
                popup.getByTestId('bitwarden-cloud-client-secret'),
              ).toHaveValue('')

              await fillSourceCredentials(popup)
              await submit.click()
              await expectImport(popup, provider, '0')
              await expect(result).toHaveAttribute(
                'data-skipped-duplicates',
                '1',
              )
              const download = [
                '/connect/token',
                '/sync',
                '/accounts/prelogin/password',
              ]
              expect(provider.requests).toEqual([
                ...mismatch,
                ...download,
                ...download,
              ])
              expect(provider.rejectedRequests).toBe(0)
              await popup.close()
            }),
          (provider) => Effect.sync(provider.close),
        )
        yield* Effect.tryPromise(async () => {
          // On unlock, the website pulls and decrypts the extension's signed event log.
          await openVaultPage(vaultPage)
          await vaultPage.getByTestId('header-lock-vault-btn').click()
          await expect(
            vaultPage.getByTestId('identity-vault-row').first(),
          ).toBeVisible()
          await unlockVaultOnLogin(vaultPage)
          await openVaultPage(vaultPage)
          const row = vaultPage
            .getByTestId('vault-group-login')
            .getByTestId('secret-row')
          await expect(row).toHaveCount(1, { timeout: 20_000 })
          await expect(row).toContainText('alice')
          await revealSecretInRow(row)
          await expect(row.getByTestId('revealed-secret')).toHaveText(
            'demo-password',
          )
        })
      }),
    (paired) => Effect.promise(() => paired.context.close()),
  )
  await Effect.runPromise(
    scenario.pipe(
      Effect.catchTag('UnknownError', (failure) => Effect.die(failure.cause)),
    ),
  )
})
