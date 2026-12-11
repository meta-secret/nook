import { assert, describe, expect, it, vi } from 'vitest'
import {
  DRIVE_FILE_SCOPE,
  DRIVE_READONLY_SCOPE,
  GoogleOAuthPrompt,
  type GoogleSharedDriveAccessRequest,
  type GoogleTokenPromptRequest,
  googleOAuthSession,
} from '$lib/auth/google/oauth'
import { OAuthFailure, OAuthFailureKind } from '$lib/auth/oauth-failure'

type TokenCallback = (response: {
  access_token: string
  expires_in: number
  error?: string
}) => void

/** A GIS stub recording one token client per requested scope string. */
function stubGoogleIdentityServices() {
  const callbacks = new Map<string, TokenCallback>()
  const requests = new Map<string, ReturnType<typeof vi.fn>>()
  const consent = { grantsAll: true }
  Object.defineProperty(window, 'google', {
    configurable: true,
    value: {
      accounts: {
        oauth2: {
          initTokenClient: vi.fn(
            (config: { scope: string; callback: TokenCallback }) => {
              callbacks.set(config.scope, config.callback)
              const requestAccessToken = vi.fn()
              requests.set(config.scope, requestAccessToken)
              return { requestAccessToken }
            },
          ),
          hasGrantedAllScopes: () => consent.grantsAll,
        },
      },
    },
  })
  return { callbacks, requests, consent }
}
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'

describe('google-oauth', () => {
  it('maps Google account lookup failures to Google sign-in guidance', () => {
    expect(
      new OAuthFailure(OAuthFailureKind.GoogleAccountLookup).translationKey,
    ).toBe(I18N_KEYS.ErrorsGoogleSignInRequired)
  })

  it('maps invalid Google configuration to Google sign-in guidance', () => {
    expect(
      new OAuthFailure(OAuthFailureKind.GoogleInvalidConfiguration)
        .translationKey,
    ).toBe(I18N_KEYS.ErrorsGoogleSignInRequired)
  })

  it('keeps Google popup outcomes mapped to Google guidance', () => {
    expect(
      new OAuthFailure(OAuthFailureKind.GoogleCancelled).translationKey,
    ).toBe(I18N_KEYS.ErrorsGoogleSignInRequired)
    expect(
      new OAuthFailure(OAuthFailureKind.GooglePopupBlocked).translationKey,
    ).toBe(I18N_KEYS.ErrorsGoogleSignInRequired)
  })

  it('keeps shared invalid configuration mapped to iCloud guidance', () => {
    expect(
      new OAuthFailure(OAuthFailureKind.InvalidConfiguration).translationKey,
    ).toBe(I18N_KEYS.ProviderSetupIcloudSignInFailed)
  })

  it('is configured with the committed client id', () => {
    expect(googleOAuthSession.isGoogleOAuthConfigured()).toBe(true)
  })

  it('keeps a current Drive authorization without asking Google', async () => {
    const { requests } = stubGoogleIdentityServices()
    const access = googleOAuthSession.driveAccess({
      tokens: {
        accessToken: 'current-token',
        expiresAt: new Date(Date.now() + 3_600_000).toISOString(),
      },
      account: { state: 'email', email: 'owner@example.com' },
    })
    const fresh = await googleOAuthSession.ensureFreshDriveAccess(access)
    expect(fresh._unsafeUnwrap()).toEqual(access)
    expect(requests.size).toBe(0)
  })

  it('refreshes silently with drive.file alone, never asking for drive.readonly', async () => {
    const { callbacks, requests } = stubGoogleIdentityServices()
    const expired = googleOAuthSession.driveAccess({
      tokens: {
        accessToken: 'expired-token',
        expiresAt: new Date(Date.now() - 1000).toISOString(),
      },
      account: { state: 'email', email: 'owner@example.com' },
    })

    const refresh = googleOAuthSession.ensureFreshDriveAccess(expired)
    await vi.waitFor(() => {
      expect(requests.get(DRIVE_FILE_SCOPE)).toHaveBeenCalledOnce()
    })
    expect([...requests.keys()]).toEqual([DRIVE_FILE_SCOPE])
    const promptRequest: GoogleTokenPromptRequest = {
      prompt: GoogleOAuthPrompt.Default,
      login_hint: 'owner@example.com',
      include_granted_scopes: true,
    }
    expect(requests.get(DRIVE_FILE_SCOPE)).toHaveBeenCalledWith(promptRequest)
    const callback = callbacks.get(DRIVE_FILE_SCOPE)
    if (!callback) throw new Error('expected a Google token callback')
    callback({ access_token: 'fresh-token', expires_in: 3600 })

    const refreshed = (await refresh)._unsafeUnwrap()
    expect(refreshed.authorization.accessToken).toBe('fresh-token')
    expect(refreshed.account).toEqual(expired.account)
  })

  it('requests the shared Drive scope with the invited account preselected', async () => {
    const { callbacks, requests } = stubGoogleIdentityServices()

    const sharedScope = `${DRIVE_FILE_SCOPE} ${DRIVE_READONLY_SCOPE}`
    const sharedRequest: GoogleSharedDriveAccessRequest = {
      prompt: GoogleOAuthPrompt.Consent,
      accountHint: ' member@example.com ',
    }
    await googleOAuthSession.initGoogleSharedDriveAuth()
    const token =
      googleOAuthSession.requestGoogleDriveSharedAccess(sharedRequest)
    // The browser must see requestAccessToken in the original click stack.
    expect(requests.get(sharedScope)).toHaveBeenCalledOnce()
    // Only the cross-account read asks for drive.readonly.
    expect([...requests.keys()]).toEqual([sharedScope])
    const promptRequest: GoogleTokenPromptRequest = {
      prompt: GoogleOAuthPrompt.Consent,
      login_hint: 'member@example.com',
      include_granted_scopes: true,
    }
    expect(requests.get(sharedScope)).toHaveBeenCalledWith(promptRequest)
    const callback = callbacks.get(sharedScope)
    if (!callback) throw new Error('expected a Google token callback')
    callback({ access_token: 'shared-token', expires_in: 3600 })

    const shared = await token
    expect(shared.isOk()).toBe(true)
    if (shared.isErr()) return
    expect(shared.value.accessToken).toBe('shared-token')
  })

  it('refuses a shared token when the account unticked a requested scope', async () => {
    const { callbacks, consent } = stubGoogleIdentityServices()
    consent.grantsAll = false
    const sharedScope = `${DRIVE_FILE_SCOPE} ${DRIVE_READONLY_SCOPE}`
    const sharedRequest: GoogleSharedDriveAccessRequest = {
      prompt: GoogleOAuthPrompt.Consent,
      accountHint: 'member@example.com',
    }
    // A fresh session: the shared one caches the earlier tests' clients.
    vi.resetModules()
    const { default: initWasm } = await import('$app-wasm')
    await initWasm()
    const fresh = await import('$lib/auth/google/oauth')
    await fresh.googleOAuthSession.initGoogleSharedDriveAuth()
    const token =
      fresh.googleOAuthSession.requestGoogleDriveSharedAccess(sharedRequest)
    const callback = callbacks.get(sharedScope)
    if (!callback) throw new Error('expected a Google token callback')
    callback({ access_token: 'partial-token', expires_in: 3600 })

    const shared = await token
    expect(shared.isErr()).toBe(true)
    if (shared.isOk()) return
    expect(shared.error.translationKey).toBe(
      I18N_KEYS.ProviderSetupGoogleScopeDenied,
    )
  })
})

it('retains the actual Drive account lookup request and status without the access token', async () => {
  const response: ResponseInit = { status: 401 }
  const fetch = vi
    .spyOn(globalThis, 'fetch')
    .mockResolvedValue(new Response('private detail', response))
  try {
    const request: Parameters<
      typeof googleOAuthSession.fetchGoogleAccountEmail
    >[0] = {
      accessToken: 'private-token',
      requireEmail: true,
    }
    const result = await googleOAuthSession.fetchGoogleAccountEmail(request)
    assert(result.isErr())
    const failure = result.error
    expect(failure.translationKey).toBe(
      I18N_KEYS.AuthStorageGoogleDriveSignInExpired,
    )
    expect(failure.failure).toEqual({
      kind: 'provider',
      detail: {
        request: { kind: 'googleDrive', detail: 'about' },
        cause: {
          kind: 'answered',
          detail: { status: 401, meaning: 'unauthorized' },
        },
      },
    })
    expect(JSON.stringify(failure)).not.toContain('private')
  } finally {
    fetch.mockRestore()
  }
})
