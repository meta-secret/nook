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
  '../../../nook-platform/nook-core/src/secrets/fixtures/bitwarden_direct_sync.json',
  import.meta.url,
)

async function fillSourceCredentials(page: Page): Promise<void> {
  await page.getByTestId('bitwarden-cloud-email').fill(fixtureAccount.email)
  await page
    .getByTestId('bitwarden-cloud-client-id')
    .fill(fixtureAccount.clientId)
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
        const popup = await page.evaluate(() => ({
          sent: document.documentElement.dataset.importSent === 'yes',
          replied: document.documentElement.dataset.importReplied === 'yes',
          sendFailed:
            document.documentElement.dataset.importSendFailed === 'yes',
        }))
        if (await locked.isVisible())
          return { outcome: 'session-ended', ...popup, ...stages() }
        if (await rejected.isVisible())
          return { outcome: 'rejected', ...popup, ...stages() }
        if (
          await result
            .and(page.locator('[data-imported="' + expected + '"]'))
            .isVisible()
        )
          return { outcome: 'imported' }
        return { outcome: 'pending', ...popup, ...stages() }
      },
      { timeout: 20_000 },
    )
    .toEqual({ outcome: 'imported' })
  return result

  function stages() {
    return {
      ...provider.stages,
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
              await popup.evaluate(() => {
                const stages = document.documentElement.dataset
                const send = chrome.runtime.sendMessage
                chrome.runtime.sendMessage = new Proxy(send, {
                  apply(target, receiver, args) {
                    if (args[0]?.type !== 'nook:popup-bitwarden-import')
                      return Reflect.apply(target, receiver, args)
                    stages.importSent = 'yes'
                    const reply = Reflect.apply(target, receiver, args)
                    void Promise.resolve(reply).then(
                      () => {
                        stages.importReplied = 'yes'
                      },
                      () => {
                        stages.importSendFailed = 'yes'
                      },
                    )
                    return reply
                  },
                })
              })
              const submit = popup.getByTestId('bitwarden-cloud-submit')
              await fillSourceCredentials(popup)
              await expect(submit).toBeDisabled()
              await popup.getByRole('radio', { name: vaultName }).check()
              expect(provider.requests).toEqual([])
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
                '/accounts/prelogin/password',
                '/sync',
              ]
              expect(provider.requests).toEqual([...download, ...download])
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
