import type { EnrollmentCodeUnlock } from '$lib/components/login/login-create-vault-chooser-contract'
import { fireEvent, render, waitFor } from '@testing-library/svelte'
import { Deferred, Effect } from 'effect'
import { ok } from 'neverthrow'
import { afterEach, expect, test, vi } from 'vitest'
import {
  DeviceProtectionStatus,
  type NookDriveInviteDiscovery,
} from '$app-wasm'
import {
  GoogleDriveOAuthScope,
  GoogleOAuthPrompt,
  GoogleOAuthInitializationOutcome,
  googleOAuthSession,
} from '$lib/auth/google/oauth'
import { EnrollmentPresentation } from '$lib/components/join/enrollment-presentation'
import FirstVaultStart from '$lib/components/login/FirstVaultStart.svelte'
import JoinThisDevice from '$lib/components/join/JoinThisDevice.svelte'
import { en, ru } from '../../fixtures/locales'
import { requireInputElement } from '../test-dom-helpers'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

const discover = vi.hoisted(() =>
  vi.fn<typeof import('$app-wasm').discover_drive_invite>(),
)
vi.mock('$app-wasm', async (load) => ({
  ...(await load<typeof import('$app-wasm')>()),
  discover_drive_invite: discover,
}))

const found: NookDriveInviteDiscovery = {
  kind: 'found',
  code: 'fixture-envelope',
}
const absent: NookDriveInviteDiscovery = { kind: 'absent' }

afterEach(() => {
  discover.mockReset()
  vi.restoreAllMocks()
})

async function receiver() {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(en)
  vault.isInitializing = false
  vault.deviceProtectionStatus = DeviceProtectionStatus.Missing
  vi.spyOn(
    googleOAuthSession,
    'prepareGoogleVaultFolderAuth',
  ).mockResolvedValue(ok(GoogleOAuthInitializationOutcome.Initialized))
  const tokens = {
    accessToken: 'fixture-grant',
    expiresAt: '2099-01-01T00:00:00Z',
  }
  const authorize = vi
    .spyOn(googleOAuthSession, 'requestGoogleAccessToken')
    .mockResolvedValue(ok(tokens))
  vi.spyOn(EnrollmentPresentation, 'valid').mockReturnValue(true)
  const use = vi.fn<(request: EnrollmentCodeUnlock) => void>()
  const props = { vault, isVerifying: false, onUseEnrollmentCode: use }
  const view = render(JoinThisDevice, props)
  const button = view.getByTestId('drive-invite-sign-in')
  await waitFor(() => expect(button.matches(':disabled')).toBe(false))
  return { vault, view, props, button, authorize, use }
}

test.each(['-', ' '])('Drive accepts %j separators', async (separator) => {
  discover.mockResolvedValue(found)
  const { vault, view, props, button, authorize, use } = await receiver()
  expect(authorize).not.toHaveBeenCalled()
  expect(discover).not.toHaveBeenCalled()
  await fireEvent.click(button)
  await waitFor(() => expect(vault.enrollmentFromUrlPending).toBe(true))
  expect(discover).toHaveBeenCalledWith('fixture-grant')
  view.unmount()
  const direct = {
    ...props,
    fromLink: true,
    code: vault.prefillEnrollmentCode,
  }
  const protection = render(JoinThisDevice, direct)
  expect(protection.getByTestId('receiver-protect-device')).toBeTruthy()
  expect(protection.queryByTestId('enrollment-password-input')).toBeFalsy()
  await fireEvent.click(protection.getByTestId('receiver-protect-device'))
  expect(protection.getByTestId('receiver-add-new-device')).toBeTruthy()
  expect(
    protection.queryByTestId('device-protection-device-passphrase-choice'),
  ).toBeFalsy()
  expect(use).not.toHaveBeenCalled()
  protection.unmount()
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  const join = render(JoinThisDevice, direct)
  expect(join.queryByTestId('enrollment-code-input')).toBeFalsy()
  expect(join.container.textContent).not.toContain('fixture-envelope')
  expect(join.container.textContent).not.toContain('fixture-grant')
  const input = requireInputElement(
    join.getByTestId('enrollment-password-input'),
  )
  expect(input.type).toBe('password')
  expect(input.getAttribute('autocapitalize')).toBe('none')
  expect(input.getAttribute('autocorrect')).toBe('off')
  expect(input.getAttribute('spellcheck')).toBe('false')
  expect(join.getByText(en.login.email_invite_hint).id).toBe(
    input.getAttribute('aria-describedby'),
  )
  const password = ['maple', 'fern', 'garden', 'blue', 'glass'].join(separator)
  input.value = password
  await fireEvent.input(input)
  await fireEvent.click(join.getByTestId('submit-enrollment-code-btn'))
  await waitFor(() => expect(use).toHaveBeenCalledOnce())
  expect(use.mock.calls[0]?.[0].password === password).toBe(true)
  expect(use.mock.calls[0]?.[0].code === found.code).toBe(true)
  expect(use.mock.calls[0]?.[0].keys).toEqual([])
  expect(input.value).toBe('')
  expect(authorize).toHaveBeenCalledOnce()
  expect(discover).toHaveBeenCalledOnce()
  await fireEvent.click(join.getByTestId('join-back'))
  expect(vault.pendingDriveInvite).toBe(false)
})

test('no Drive invitation leaves manual entry available and never enrolls', async () => {
  discover.mockResolvedValue(absent)
  const { view, vault, button, use, authorize } = await receiver()
  await fireEvent.click(button)
  expect(authorize).toHaveBeenCalledExactlyOnceWith({
    prompt: GoogleOAuthPrompt.SelectAccount,
    scope: GoogleDriveOAuthScope.VaultFolder,
    includeGrantedScopes: false,
    accountHint: '',
  })
  expect(await view.findByText(en.login.email_invite_missing)).toBeTruthy()
  expect(view.queryByTestId('join-use-link')).toBeFalsy()
  expect(view.getByTestId('enrollment-code-input').matches(':disabled')).toBe(
    false,
  )
  expect(vault.pendingDriveInvite).toBe(false)
  expect(use).not.toHaveBeenCalled()
})

test('a rejected Drive lookup shows a localized failure without staging an invitation', async () => {
  discover.mockRejectedValue(new Error('fixture-private-detail'))
  const { view, vault, button, use } = await receiver()
  await fireEvent.click(button)
  expect(
    await view.findByText(en.login.email_invite_lookup_failed),
  ).toBeTruthy()
  expect(view.container.textContent).not.toContain('fixture-private-detail')
  expect(vault.pendingDriveInvite).toBe(false)
  expect(use).not.toHaveBeenCalled()
})

test('leaving the receiver discards a delayed Drive discovery', async () => {
  const reply = Effect.runSync(Deferred.make<NookDriveInviteDiscovery>())
  const delayed = Effect.runPromise(Deferred.await(reply))
  discover.mockReturnValue(delayed)
  const { view, vault, button } = await receiver()
  await fireEvent.click(button)
  await waitFor(() => expect(discover).toHaveBeenCalledOnce())
  view.unmount()
  Effect.runSync(Deferred.succeed(reply, found))
  await delayed
  expect(vault.pendingDriveInvite).toBe(false)
  expect(vault.enrollmentFromUrlPending).toBe(false)
})

test('locking drops the pending envelope and authorization', async () => {
  discover.mockResolvedValue(found)
  const { vault, button } = await receiver()
  await fireEvent.click(button)
  await waitFor(() => expect(vault.enrollmentFromUrlPending).toBe(true))
  vault.clearUnlockedSession(false)
  expect(vault.pendingDriveInvite).toBe(false)
  expect(vault.enrollmentFromUrlPending).toBe(false)
  expect(vault.prefillEnrollmentCode).toBe('')
})

test.each([
  DeviceProtectionStatus.DevicePassphrase,
  DeviceProtectionStatus.Unlocked,
])(
  'a PIN profile shows passkey guidance without starting Drive authorization (%s)',
  (status) => {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(en)
    vault.deviceProtectionLockedStatus = DeviceProtectionStatus.DevicePassphrase
    vault.deviceProtectionStatus = status
    const prepare = vi.spyOn(googleOAuthSession, 'prepareGoogleVaultFolderAuth')
    const props = { vault, isVerifying: false, onUseEnrollmentCode: vi.fn() }
    const view = render(JoinThisDevice, props)
    expect(view.getByText(en.login.email_invite_passkey_required)).toBeTruthy()
    expect(view.queryByTestId('drive-invite-sign-in')).toBeFalsy()
    expect(view.getByTestId('enrollment-code-input')).toBeTruthy()
    expect(prepare).not.toHaveBeenCalled()
  },
)

test.each([
  'maple-fern-garden-blue-glass',
  'maple-fern-garden-blue-glass-river-field-mist-hill-ocean',
  'maple fern garden blue glass river field mist hill ocean',
])(
  'private entry forwards the full pasted phrase unchanged and clears it (%#)',
  async (phrase) => {
    discover.mockResolvedValue(found)
    const { vault, view, props, button, use } = await receiver()
    await fireEvent.click(button)
    await waitFor(() => expect(vault.enrollmentFromUrlPending).toBe(true))
    view.unmount()
    vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    const direct = {
      ...props,
      fromLink: true,
      code: vault.prefillEnrollmentCode,
    }
    const join = render(JoinThisDevice, direct)
    const field = requireInputElement(
      join.getByTestId('enrollment-password-input'),
    )
    field.value = phrase
    await fireEvent.input(field, { inputType: 'insertFromPaste' })
    expect(field.getAttribute('value')).toBeFalsy()
    await fireEvent.submit(join.getByTestId('join-form'))
    await waitFor(() => expect(use).toHaveBeenCalledOnce())
    expect(use).toHaveBeenCalledWith({
      code: direct.code,
      password: phrase,
      keys: [],
    })
    expect(field.value).toBe('')
    field.value = phrase
    await fireEvent.input(field)
    join.unmount()
    expect(field.value).toBe('')
  },
)

test.each([en, ru])(
  'a clean join address offers Drive and optional manual entry without authorizing before a click',
  async (locale) => {
    const original = window.location.href
    try {
      window.history.replaceState({}, '', '/join')
      const vault = VaultStateTestFixture.create()
      vault.translations = JSON.stringify(locale)
      vault.isInitializing = false
      vault.deviceProtectionStatus = DeviceProtectionStatus.Missing
      vi.spyOn(
        googleOAuthSession,
        'prepareGoogleVaultFolderAuth',
      ).mockResolvedValue(ok(GoogleOAuthInitializationOutcome.Initialized))
      const authorize = vi.spyOn(googleOAuthSession, 'requestGoogleAccessToken')
      const use = vi.fn()
      const create = vi.fn()
      const view = render(FirstVaultStart, {
        vault,
        isBusy: false,
        isVerifying: false,
        onCreate: create,
        onConnectStorage: vi.fn(),
        onUseEnrollmentCode: use,
      })
      const signIn = await view.findByTestId('drive-invite-sign-in')
      await waitFor(() => expect(signIn.matches(':disabled')).toBe(false))
      const manual = view.getByTestId('join-use-link')
      expect(manual.closest('details')?.open).toBe(false)
      expect(manual.textContent?.trim()).toBe(locale.receiver.use_invite_link)
      await fireEvent.click(manual)
      expect(manual.closest('details')?.open).toBe(true)
      expect(
        requireInputElement(view.getByTestId('enrollment-code-input')).value,
      ).toBe('')
      expect(view.queryByTestId('enrollment-password-input')).toBeFalsy()
      expect(vault.enrollmentFromUrlPending).toBe(false)
      expect(vault.prefillEnrollmentCode).toBe('')
      expect(window.location.pathname).toBe('/join')
      expect(window.location.search + window.location.hash).toBe('')
      await fireEvent.click(view.getByTestId('join-back'))
      await waitFor(() =>
        expect(document.activeElement).toBe(
          view.getByTestId('welcome-returning'),
        ),
      )
      expect(window.location.pathname).toBe('/vault')
      expect(authorize).not.toHaveBeenCalled()
      expect(discover).not.toHaveBeenCalled()
      expect(use).not.toHaveBeenCalled()
      expect(create).not.toHaveBeenCalled()
    } finally {
      window.history.replaceState({}, '', original)
    }
  },
)

test.each(['local vault', 'pending enrollment'])(
  'the public join address does not override a %s',
  async (existing) => {
    const original = window.location.href
    try {
      window.history.replaceState({}, '', '/join')
      const vault = VaultStateTestFixture.create()
      vault.translations = JSON.stringify(en)
      vault.isInitializing = false
      vault.deviceProtectionStatus = DeviceProtectionStatus.Missing
      vault.localVaultPresent = existing === 'local vault'
      vault.enrollmentFromUrlPending = existing === 'pending enrollment'
      const authorize = vi.spyOn(googleOAuthSession, 'requestGoogleAccessToken')
      const view = render(FirstVaultStart, {
        vault,
        isBusy: false,
        isVerifying: false,
        onCreate: vi.fn(),
        onConnectStorage: vi.fn(),
        onUseEnrollmentCode: vi.fn(),
      })
      expect(view.queryByTestId('drive-invite-sign-in')).toBeFalsy()
      expect(view.queryByTestId('join-use-link')).toBeFalsy()
      expect(authorize).not.toHaveBeenCalled()
      expect(discover).not.toHaveBeenCalled()
    } finally {
      window.history.replaceState({}, '', original)
    }
  },
)
