import { expect, test } from '@playwright/test'
import { Effect } from 'effect'
import { openPasswordManagerImport } from '../../nook-web-app/e2e/helpers/password-import'
import {
  revealSecretInRow,
  unlockVaultOnLogin,
} from '../../nook-web-app/e2e/helpers/settings-auth'
import { openVaultPage } from '../../nook-web-app/e2e/helpers/workspace-navigation'
import { isHostedSmoke } from './helpers/extension-smoke-runtime'
import { launchPairedPinExtension } from './helpers/paired-pin-extension'

import {
  mockOffscreenProvider,
  type PausedRequest,
} from './helpers/offscreen-provider'
import fixture from '../../../nook-platform/nook-integrations/src/proton_pass/fixtures/authorized.json' with { type: 'json' }

const origin = 'https://pass-api.proton.me'
const sessionPath = '/account/v4/personal-access-token/session'
const sharePath = '/pass/v1/share'
const keyPath = '/pass/v1/share/vault-test/key?Page=0&PageSize=100'
const itemPath = '/pass/v1/share/vault-test/item?PageSize=100'
const logoutPath = '/core/v4/auth'

function protonResponse(request: PausedRequest['request']) {
  const [token, localKey] = fixture.pat.split('::')
  const { method, url, postData: body = '' } = request
  const headers = new Headers(request.headers)
  if (!localKey || JSON.stringify(request).includes(localKey))
    throw new Error('Local key exposed')
  if (
    method === 'POST' &&
    url === origin + sessionPath &&
    body === JSON.stringify({ Token: token })
  )
    return JSON.stringify(fixture.session)
  const session = fixture.session.Session
  if (
    body !== '' ||
    headers.get('x-pm-uid') !== session.SessionUID ||
    headers.get('authorization') !== 'Bearer ' + session.AccessToken
  )
    throw new Error('Invalid session request')
  if (method === 'GET') {
    if (url === origin + sharePath) return JSON.stringify(fixture.shares)
    if (url === origin + keyPath) return JSON.stringify(fixture.keys)
    if (url === origin + itemPath) return JSON.stringify(fixture.items)
  }
  if (method === 'DELETE' && url === origin + logoutPath)
    return JSON.stringify({ Code: 1000 })
  throw new Error('Unexpected provider request')
}

test('imports a Proton Pass login into a paired vault and skips it on retry', async ({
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
      chromiumArgs: ['--host-resolver-rules=MAP *.proton.me ~NOTFOUND'],
    }),
  )
  const scenario = Effect.acquireUseRelease(
    pairedContext,
    (paired) =>
      Effect.gen(function* () {
        const { context, extensionId, vaultPage, userDataDir, vaultName } =
          paired
        const mock = Effect.tryPromise(() =>
          mockOffscreenProvider({
            userDataDir,
            extensionId,
            respond: protonResponse,
          }),
        )
        yield* Effect.acquireUseRelease(
          mock,
          (provider) =>
            Effect.tryPromise(async () => {
              await openPasswordManagerImport(vaultPage, 'proton-pass')
              const [popup] = await Promise.all([
                context.waitForEvent('page'),
                vaultPage.getByTestId('proton-pass-open').click(),
              ])
              await expect(popup).toHaveURL(
                'chrome-extension://' +
                  extensionId +
                  '/popup/index.html?intent=proton-pass-import',
              )
              const submit = popup.getByTestId('proton-pass-submit')
              await popup.getByTestId('proton-pass-token').fill(fixture.pat)
              await expect(submit).toBeDisabled()
              await popup.getByRole('radio', { name: vaultName }).check()
              expect(provider.requests).toEqual([])
              await submit.click()
              const result = popup.getByTestId('proton-pass-result')
              await expect(result).toHaveAttribute('data-imported', '1', {
                timeout: 20_000,
              })
              await expect(popup.getByTestId('proton-pass-token')).toHaveValue(
                '',
              )

              await popup.getByTestId('proton-pass-token').fill(fixture.pat)
              await submit.click()
              await expect(result).toHaveAttribute('data-imported', '0', {
                timeout: 20_000,
              })
              await expect(result).toHaveAttribute(
                'data-skipped-duplicates',
                '1',
              )
              const download = [
                sessionPath,
                sharePath,
                keyPath,
                itemPath,
                logoutPath,
              ].map((path) => path.split('?')[0])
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
            'proton-demo-password',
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
