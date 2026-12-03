import { fireEvent, render, waitFor } from '@testing-library/svelte'
import { tick } from 'svelte'
import { Deferred, Effect } from 'effect'
import { ok, err } from 'neverthrow'
import { afterEach, expect, test, vi } from 'vitest'
import type { GoogleDriveAccess } from '$app-wasm'
import {
  googleOAuthSession,
  GoogleOAuthInitializationOutcome,
  GoogleAccountIdentityKind,
} from '$lib/auth/google/oauth'
import { OAuthFailure, OAuthFailureKind } from '$lib/auth/oauth-failure'
import EnrollmentGrantAccess from '$lib/components/join/EnrollmentGrantAccess.svelte'
import { EnrollmentCloudAccess } from '$lib/components/join/enrollment-presentation'
import { ProviderSetupKinds } from '$lib/vault/provider-setup-kinds'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import en from '../../../../../nook-platform/nook-app-common/locales/en.json' with { type: 'json' }

afterEach(() => vi.restoreAllMocks())

function held<T>() {
  const result = Effect.runSync(Deferred.make<T>())
  return {
    wait: Effect.runPromise(Deferred.await(result)),
    finish: (value: T) => Effect.runSync(Deferred.succeed(result, value)),
  }
}

function receiving(saved = false) {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(en)
  const account = 'member@example.com'
  const authorization = {
    accessToken: 'fixture-token',
    expiresAt: '2099-01-01T00:00:00Z',
  }
  const connect = vi
    .fn<(access?: GoogleDriveAccess) => Promise<void>>()
    .mockResolvedValue()
  const prep =
    held<
      Awaited<ReturnType<typeof googleOAuthSession.initGoogleSharedDriveAuth>>
    >()
  const popup =
    held<
      Awaited<
        ReturnType<typeof googleOAuthSession.requestGoogleDriveSharedAccess>
      >
    >()
  const lookup =
    held<
      Awaited<ReturnType<typeof googleOAuthSession.fetchGoogleAccountEmail>>
    >()
  vi.spyOn(googleOAuthSession, 'initGoogleSharedDriveAuth').mockReturnValue(
    prep.wait,
  )
  const signIn = vi
    .spyOn(googleOAuthSession, 'requestGoogleDriveSharedAccess')
    .mockReturnValue(popup.wait)
  const email = vi
    .spyOn(googleOAuthSession, 'fetchGoogleAccountEmail')
    .mockReturnValue(lookup.wait)
  const view = render(EnrollmentGrantAccess, {
    vault,
    onContinue: connect,
    clouds: [
      {
        kind: ProviderSetupKinds.GOOGLE_DRIVE,
        access: EnrollmentCloudAccess.Shared,
        account,
        saved,
      },
    ],
  })
  const ready = async () => {
    prep.finish(ok(GoogleOAuthInitializationOutcome.Initialized))
    await waitFor(() =>
      expect(view.getByTestId('join-google-sign-in').matches(':disabled')).toBe(
        false,
      ),
    )
  }
  return {
    vault,
    account,
    authorization,
    view,
    ready,
    popup,
    signIn,
    lookup,
    email,
    connect,
  }
}

test('announces the actual pending operation, opens the popup in the click, and admits once', async () => {
  const {
    account,
    authorization,
    view,
    ready,
    popup,
    signIn,
    lookup,
    email,
    connect,
  } = receiving(true)
  expect(view.getByRole('status').textContent).toContain(
    en.receiver.preparing_google,
  )
  await ready()
  const joined = held<void>()
  connect.mockReturnValue(joined.wait)
  const button = view.getByTestId('join-google-sign-in')
  button.click()
  expect(signIn).toHaveBeenCalledTimes(1)
  button.click()
  await tick()
  expect(view.getByRole('status').textContent).toContain(
    en.receiver.waiting_google,
  )
  expect(
    view.getByTestId('submit-enrollment-code-btn').matches(':disabled'),
  ).toBe(true)
  expect(signIn).toHaveBeenCalledTimes(1)
  popup.finish(ok(authorization))
  await waitFor(() =>
    expect(view.getByRole('status').textContent).toContain(
      en.receiver.checking_google,
    ),
  )
  expect(email).toHaveBeenCalledTimes(1)
  expect(connect).not.toHaveBeenCalled()
  lookup.finish(
    ok({ kind: GoogleAccountIdentityKind.Available, label: account }),
  )
  await waitFor(() =>
    expect(view.getByRole('status').textContent).toContain(
      en.receiver.connecting,
    ),
  )
  expect(connect).toHaveBeenCalledExactlyOnceWith({
    authorization,
    account: { state: 'email', email: account },
  })
  joined.finish()
  await waitFor(() => expect(view.queryByRole('status')).toBeFalsy())
})

test('cancellation and a failed saved-account admission permit retry without carrying the old error into Google sign-in', async () => {
  const { vault, view, ready, popup, connect, signIn } = receiving(true)
  await ready()
  await fireEvent.click(view.getByTestId('join-google-sign-in'))
  popup.finish(err(new OAuthFailure(OAuthFailureKind.GoogleCancelled)))
  await waitFor(() =>
    expect(view.getByRole('alert').textContent).toContain(
      en.join.google_cancelled,
    ),
  )
  expect(connect).not.toHaveBeenCalled()
  const joined = held<void>()
  connect.mockImplementationOnce(async () => {
    await joined.wait
    vault.errorMsg = 'fixture admission failed'
  })
  await fireEvent.click(view.getByTestId('submit-enrollment-code-btn'))
  expect(view.getByRole('status').textContent).toContain(en.receiver.connecting)
  expect(view.queryByRole('alert')).toBeFalsy()
  expect(signIn).toHaveBeenCalledTimes(1)
  joined.finish()
  await waitFor(() => expect(view.queryByRole('status')).toBeFalsy())
  expect(vault.errorMsg).toBe('fixture admission failed')
  expect(connect).toHaveBeenCalledTimes(1)
  await fireEvent.click(view.getByTestId('join-google-sign-in'))
  expect(vault.errorMsg).toBe('')
})

test.each(['invitation', 'credential'])(
  'a changed %s cannot admit a late Google authorization',
  async (change) => {
    const {
      vault,
      view,
      ready,
      popup,
      lookup,
      account,
      authorization,
      connect,
    } = receiving()
    await ready()
    await fireEvent.click(view.getByTestId('join-google-sign-in'))
    popup.finish(ok(authorization))
    await waitFor(() =>
      expect(view.getByRole('status').textContent).toContain(
        en.receiver.checking_google,
      ),
    )
    if (change === 'invitation') vault.enrollmentJoinRevision += 1
    else await view.rerender({ hasKey: true })
    lookup.finish(
      ok({ kind: GoogleAccountIdentityKind.Available, label: account }),
    )
    await waitFor(() => expect(view.queryByRole('status')).toBeFalsy())
    expect(connect).not.toHaveBeenCalled()
  },
)
