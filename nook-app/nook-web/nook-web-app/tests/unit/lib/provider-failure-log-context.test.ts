import { expect, test } from 'vitest'
import type { NookFailure } from '$app-wasm'
import { NookFailureFixture } from '../nook-failure-fixture'
import { NativeVaultStorageFailure } from '$lib/runtime/storage-failure'
import { ProviderFailureLogContext } from '$lib/vault/provider-failure-log-context'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'

test('a saved sign-in rejection keeps the original status, join step and separate rollback cause', () => {
  const failure: NookFailure = {
    kind: 'flow',
    detail: {
      kind: 'inviteJoin',
      detail: {
        grant: {
          kind: 'sharedSignIn',
          detail: { provider: 'googleDrive', token: 'savedProvider' },
        },
        step: { kind: 'provider', detail: 'tokenValidation' },
        source: {
          kind: 'provider',
          detail: {
            request: { kind: 'googleDrive', detail: 'about' },
            cause: {
              kind: 'answered',
              detail: { status: 401, meaning: 'unauthorized' },
            },
          },
        },
        switchBack: {
          kind: 'failed',
          detail: { kind: 'browser', detail: 'lockFailed' },
        },
      },
    },
  }
  const caught = new NativeVaultStorageFailure(new NookFailureFixture(failure))
  const report = caught.report(I18N_KEYS.ProviderIdentitiesJoinFailed)
  expect(report.failure).toEqual(failure)
  expect(report.messageKey).toBe(I18N_KEYS.AuthStorageGoogleDriveSignInExpired)
  expect(report.operation).toBe(I18N_KEYS.ProviderIdentitiesJoinFailed)
  expect(JSON.stringify(report)).not.toContain('unit-test-secret')
})

test('a forged message cannot turn another exception into a provider refusal', () => {
  const failure = new NativeVaultStorageFailure(
    new Error(I18N_KEYS.AuthStorageGithubTokenRejected),
  )
  const request: Parameters<typeof ProviderFailureLogContext.from>[0] = {
    provider_type: 'github',
    failure_kind: failure.kind,
    report: failure.report(I18N_KEYS.ErrorsVaultConnectionFailed),
  }
  const serialized = ProviderFailureLogContext.from(request).serialize()
  expect(serialized).not.toContain(I18N_KEYS.AuthStorageGithubTokenRejected)
  expect(serialized).toContain(I18N_KEYS.ErrorsVaultConnectionFailed)
  expect(serialized).toContain('"class":"error"')
})
