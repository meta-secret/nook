import { fireEvent, render, waitFor } from '@testing-library/svelte'
import { Deferred, Effect } from 'effect'
import { ok } from 'neverthrow'
import { afterEach, expect, test, vi } from 'vitest'
import { DeviceProtectionStatus } from '$app-wasm'
import {
  GoogleOAuthInitializationOutcome,
  googleOAuthSession,
} from '$lib/auth/google/oauth'
import { EnrollmentPresentation } from '$lib/components/join/enrollment-presentation'
import JoinThisDevice from '$lib/components/join/JoinThisDevice.svelte'
import { en } from '../../fixtures/locales'
import { requireInputElement } from '../test-dom-helpers'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

const discover = vi.hoisted(() => vi.fn<typeof import('$app-wasm').discover_drive_invite>())
vi.mock('$app-wasm', async (load) => ({
  ...(await load<typeof import('$app-wasm')>()),
  discover_drive_invite: discover,
}))

afterEach(() => {
  discover.mockReset()
  vi.restoreAllMocks()
})

async function receiver() {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(en)
  vault.isInitializing = false
  vault.deviceProtectionStatus = DeviceProtectionStatus.Missing
  vi.spyOn(googleOAuthSession, 'initGoogleSharedDriveAuth').mockResolvedValue(
    ok(GoogleOAuthInitializationOutcome.Initialized),
  )
  const tokens = {
    accessToken: 'fixture-grant',
    expiresAt: '2099-01-01T00:00:00Z',
  }
  const authorize = vi
    .spyOn(googleOAuthSession, 'requestGoogleDriveSharedAccess')
    .mockResolvedValue(ok(tokens))
  vi.spyOn(EnrollmentPresentation, 'valid').mockReturnValue(true)
  const use = vi.fn()
  const props = { vault, isVerifying: false, onUseEnrollmentCode: use }
  const view = render(JoinThisDevice, props)
  const button = view.getByTestId('drive-invite-sign-in')
  await waitFor(() => expect(button.matches(':disabled')).toBe(false))
  return { vault, view, props, button, authorize, use }
}

test('a single explicit Drive sign-in carries the invitation through protection to phrase-only enrollment', async () => {
  discover.mockResolvedValue('fixture-envelope')
  const { vault, view, props, button, authorize, use } = await receiver()
  expect(authorize).not.toHaveBeenCalled()
  expect(discover).not.toHaveBeenCalled()
  await fireEvent.click(button)
  await waitFor(() => expect(vault.enrollmentFromUrlPending).toBe(true))
  expect(discover).toHaveBeenCalledWith('fixture-grant')
  view.unmount()
  const direct = { ...props, fromLink: true, code: vault.prefillEnrollmentCode }
  const protection = render(JoinThisDevice, direct)
  expect(protection.getByTestId('receiver-protect-device')).toBeTruthy()
  expect(protection.queryByTestId('enrollment-password-input')).toBeFalsy()
  expect(use).not.toHaveBeenCalled()
  protection.unmount()
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  const join = render(JoinThisDevice, direct)
  expect(join.queryByTestId('enrollment-code-input')).toBeFalsy()
  expect(join.container.textContent).not.toContain('fixture-envelope')
  expect(join.container.textContent).not.toContain('fixture-grant')
  const input = requireInputElement(join.getByTestId('enrollment-password-input'))
  input.value = 'fixture phrase'
  await fireEvent.input(input)
  await fireEvent.click(join.getByTestId('submit-enrollment-code-btn'))
  await waitFor(() => expect(use).toHaveBeenCalledOnce())
  expect(use).toHaveBeenCalledWith({
    code: 'fixture-envelope',
    password: 'fixture phrase',
    keys: [],
  })
  expect(input.value).toBe('')
  expect(authorize).toHaveBeenCalledOnce()
  expect(discover).toHaveBeenCalledOnce()
  await fireEvent.click(join.getByTestId('join-back'))
  expect(vault.pendingDriveInvite).toBe(false)
})

test('no Drive invitation leaves manual entry available and never enrolls', async () => {
  const { view, vault, button, use } = await receiver()
  await fireEvent.click(button)
  expect(await view.findByText(en.login.email_invite_missing)).toBeTruthy()
  expect(view.getByTestId('enrollment-code-input').matches(':disabled')).toBe(false)
  expect(vault.pendingDriveInvite).toBe(false)
  expect(use).not.toHaveBeenCalled()
})

test('leaving the receiver discards a delayed Drive discovery', async () => {
  const reply = Effect.runSync(Deferred.make<string>())
  const delayed = Effect.runPromise(Deferred.await(reply))
  discover.mockReturnValue(delayed)
  const { view, vault, button } = await receiver()
  await fireEvent.click(button)
  await waitFor(() => expect(discover).toHaveBeenCalledOnce())
  view.unmount()
  Effect.runSync(Deferred.succeed(reply, 'fixture-envelope'))
  await delayed
  expect(vault.pendingDriveInvite).toBe(false)
  expect(vault.enrollmentFromUrlPending).toBe(false)
})

test('locking drops the pending envelope and authorization', async () => {
  discover.mockResolvedValue('fixture-envelope')
  const { vault, button } = await receiver()
  await fireEvent.click(button)
  await waitFor(() => expect(vault.enrollmentFromUrlPending).toBe(true))
  vault.clearUnlockedSession(false)
  expect(vault.pendingDriveInvite).toBe(false)
  expect(vault.enrollmentFromUrlPending).toBe(false)
  expect(vault.prefillEnrollmentCode).toBe('')
})
