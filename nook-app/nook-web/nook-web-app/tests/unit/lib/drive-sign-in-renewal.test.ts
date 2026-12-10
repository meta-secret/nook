import { afterEach, describe, expect, test, vi } from 'vitest'
import { err, ok } from 'neverthrow'
import type { StorageProvider } from '$app-wasm'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import {
  GoogleDriveOAuthScope,
  googleOAuthSession,
} from '$lib/auth/google/oauth'
import { OAuthFailure, OAuthFailureKind } from '$lib/auth/oauth-failure'
import { OAuthOperationOutcome, VaultOAuthActions } from '$lib/vault/oauth'
import { ProviderPersistenceOutcome } from '$lib/vault/providers.svelte'
import type { VaultState } from '$lib/vault.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import {
  ProviderFixtureCredentials,
  ProviderRowFixture,
} from '../provider-fixtures'

const RENEWED_TOKENS = {
  accessToken: 'TEST-ONLY-renewed-drive-token',
  expiresAt: '2099-06-01T00:00:00.000Z',
}

/** A vault whose two saved rows share one Drive folder, kept in memory. */
function vaultWithSavedDrive(): VaultState {
  const state = VaultStateTestFixture.create()
  state.providers = [
    ProviderRowFixture.googleDrive(ProviderRowFixture.unscoped('drive-a')),
    ProviderRowFixture.googleDrive(ProviderRowFixture.unscoped('drive-b')),
  ]
  vi.spyOn(state, 'persistProviders').mockImplementation(async (options) => {
    state.providers = [...options.providers]
    return ok(ProviderPersistenceOutcome.Persisted)
  })
  return state
}

function driveToken(row: StorageProvider): string {
  if (row.provider.type !== 'oauth-file') throw new Error('not a Drive row')
  if (row.provider.preset !== 'google-drive') throw new Error('not a Drive row')
  return row.provider.authorization.accessToken
}

describe('renewing an expired Google Drive sign-in', () => {
  afterEach(() => vi.restoreAllMocks())

  test('asks Google once per saved folder and every row keeps the new token', async () => {
    const state = vaultWithSavedDrive()
    const tokenRequest = vi
      .spyOn(googleOAuthSession, 'requestGoogleAccessToken')
      .mockResolvedValue(ok(RENEWED_TOKENS))

    await expect(
      new VaultOAuthActions(state).renewDriveSignIns(),
    ).resolves.toEqual(ok(OAuthOperationOutcome.GoogleTokensApplied))

    expect(tokenRequest).toHaveBeenCalledTimes(1)
    expect(tokenRequest).toHaveBeenCalledWith(
      expect.objectContaining({
        scope: GoogleDriveOAuthScope.VaultFolder,
        accountHint: ProviderFixtureCredentials.ACCOUNT,
        includeGrantedScopes: true,
      }),
    )
    expect(state.providers.map(driveToken)).toEqual([
      RENEWED_TOKENS.accessToken,
      RENEWED_TOKENS.accessToken,
    ])
  })

  test('a refused sign-in leaves the saved rows as they were', async () => {
    const state = vaultWithSavedDrive()
    const refused = new OAuthFailure(OAuthFailureKind.GoogleCancelled)
    vi.spyOn(googleOAuthSession, 'requestGoogleAccessToken').mockResolvedValue(
      err(refused),
    )

    await expect(
      new VaultOAuthActions(state).renewDriveSignIns(),
    ).resolves.toEqual(err(refused))
    expect(state.providers.map(driveToken)).toEqual([
      ProviderFixtureCredentials.DRIVE_TOKEN,
      ProviderFixtureCredentials.DRIVE_TOKEN,
    ])
  })

  test('the error bar offers a new sign-in only for an expired Drive sign-in', () => {
    const state = VaultStateTestFixture.create()
    state.errorMsg = state.t(I18N_KEYS.AuthStorageSyncFailed)
    expect(state.driveSignInExpired).toBe(false)

    state.errorMsg = state.t(I18N_KEYS.AuthStorageGoogleDriveSignInExpired)
    expect(state.driveSignInExpired).toBe(true)
  })
})
