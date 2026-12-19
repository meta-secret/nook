import { fireEvent, render, waitFor } from '@testing-library/svelte'
import { Deferred, Effect } from 'effect'
import { PaintOpportunity } from '$lib/runtime/paint-opportunity'
import { tick } from 'svelte'
import { ok, err } from 'neverthrow'
import { afterEach, expect, test, vi } from 'vitest'
import { DeviceProtectionStatus } from '$app-wasm'
import {
  DeviceProtectionActions,
  DeviceProtectionActionOutcome,
} from '$lib/vault/device-protection.svelte'
import {
  EnrollmentCloudAccess,
  EnrollmentPresentation,
} from '$lib/components/join/enrollment-presentation'
import { ProviderSetupKinds } from '$lib/vault/provider-setup-kinds'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import JoinThisDevice from '$lib/components/join/JoinThisDevice.svelte'
import { requireInputElement } from '../test-dom-helpers'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { en, ru } from '../../fixtures/locales'

afterEach(() => vi.restoreAllMocks())

function receiving(locale = en) {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(locale)
  vault.isInitializing = false
  vault.deviceProtectionStatus = DeviceProtectionStatus.Passkey
  vi.spyOn(EnrollmentPresentation, 'valid').mockReturnValue(true)
  const decrypt = vi
    .spyOn(EnrollmentPresentation, 'open')
    .mockReturnValue(
      ok([
        { kind: ProviderSetupKinds.S3, access: EnrollmentCloudAccess.Included },
      ]),
    )
  const use = vi.fn()
  const view = render(JoinThisDevice, {
    vault,
    fromLink: true,
    code: 'opaque',
    isVerifying: false,
    onUseEnrollmentCode: use,
  })
  return { vault, view, decrypt, use }
}

test.each([en, ru])(
  'an invitation names this device before and during setup',
  async (locale) => {
    const { vault, view } = receiving(locale)
    const name = locale.receiver.setup_device
    expect(
      view.getByRole('heading', { name: locale.add_device.receiver_opened }),
    ).toBeTruthy()
    expect(view.getByText(locale.first_run.guide.protect_purpose)).toBeTruthy()
    vault.deviceProtectionStatus = DeviceProtectionStatus.Missing
    await tick()
    expect(view.getByText(locale.first_run.guide.protect_purpose)).toBeTruthy()
    await fireEvent.click(view.getByRole('button', { name }))
    expect(view.getByRole('heading', { name })).toBeTruthy()
    expect(view.getByText(locale.first_run.guide.protect_purpose)).toBeTruthy()
    expect(view.getByRole('group', { name })).toBe(document.activeElement)
    expect(
      view.queryByRole('heading', { name: locale.first_run.protect_title }),
    ).toBeFalsy()
  },
)

test.each([en, ru])(
  'an unconfigured receiver separates a new local key from restoring a device',
  async (locale) => {
    const { vault, view, decrypt } = receiving(locale)
    vault.deviceProtectionStatus = DeviceProtectionStatus.Missing
    const add = vi
      .spyOn(DeviceProtectionActions.prototype, 'setupInvitedDeviceWithPasskey')
      .mockResolvedValue(DeviceProtectionActionOutcome.PasskeyNotAllowed)
    const restore = vi
      .spyOn(
        DeviceProtectionActions.prototype,
        'recoverDeviceProtectionWithPasskey',
      )
      .mockResolvedValue(DeviceProtectionActionOutcome.Incomplete)
    await fireEvent.click(view.getByTestId('receiver-protect-device'))
    const primary = view.getByRole('button', {
      name: locale.receiver.add_new_device,
      description: locale.receiver.add_new_device_hint,
    })
    const alternative = view.getByRole('button', {
      name: locale.receiver.restore_device,
      description: locale.receiver.restore_device_hint,
    })
    expect(view.queryByText(locale.first_run.or)).toBeFalsy()
    expect(
      primary.compareDocumentPosition(alternative) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    await fireEvent.click(primary)
    await waitFor(() => expect(document.activeElement).toBe(primary))
    expect(add).toHaveBeenCalledOnce()
    expect(restore).not.toHaveBeenCalled()
    await fireEvent.click(alternative)
    expect(restore).toHaveBeenCalledOnce()
    expect(add).toHaveBeenCalledOnce()
    await fireEvent.click(
      view.getByTestId('device-protection-create-new-choice'),
    )
    expect(view.getByTestId('device-protection-enrollment-form')).toBeTruthy()
    expect(decrypt).not.toHaveBeenCalled()
  },
)

test('an existing protected browser cannot replace its device key', async () => {
  const { view } = receiving()
  await fireEvent.click(view.getByTestId('receiver-protect-device'))
  expect(view.queryByTestId('receiver-add-new-device')).toBeFalsy()
  expect(view.queryByText(en.receiver.restore_device)).toBeFalsy()
})

test('a browser unlocked for the invite explains that its existing key will be used', async () => {
  const { vault, view } = receiving()
  vi.spyOn(
    DeviceProtectionActions.prototype,
    'unlockDeviceProtection',
  ).mockImplementation(async () => {
    vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    return DeviceProtectionActionOutcome.Ready
  })
  await fireEvent.click(view.getByTestId('receiver-protect-device'))
  await fireEvent.click(view.getByTestId('device-protection-unlock-btn'))
  expect(await view.findByText(en.receiver.configured_device_hint)).toBeTruthy()
  expect(view.getByTestId('enrollment-password-input')).toBeTruthy()
})

test('cancelled protection holds no invitation phrase or authorization to replay on a subsequent unlock', async () => {
  const { vault, view, decrypt, use } = receiving()
  expect(view.queryByRole('dialog')).toBeFalsy()
  expect(view.queryByTestId('enrollment-password-input')).toBeFalsy()
  const protect = view.getByTestId('receiver-protect-device')
  await fireEvent.click(protect)
  expect(view.queryByRole('dialog')).toBeFalsy()
  expect(
    view
      .getByTestId('receiver-actions')
      .contains(view.getByTestId('device-protection-unlock-btn')),
  ).toBe(true)
  await fireEvent.click(view.getByTestId('receiver-cancel-protection'))
  await waitFor(() =>
    expect(document.activeElement).toBe(
      view.getByTestId('receiver-protect-device'),
    ),
  )
  const revision = vault.enrollmentJoinRevision
  view.unmount()
  expect(vault.enrollmentJoinRevision).toBeGreaterThan(revision)
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  await tick()
  expect(decrypt).not.toHaveBeenCalled()
  expect(use).not.toHaveBeenCalled()
})

test('only the committed join can hand off without invalidating its cleanup', () => {
  const { vault, view } = receiving()
  const revision = vault.enrollmentJoinRevision
  vault.enrollmentHandoffRevision = revision
  view.unmount()
  expect(vault.enrollmentJoinRevision).toBe(revision)
  expect(vault.enrollmentHandoffRevision).toBe(false)
})

test('a stale handoff cannot keep a later abandoned invitation alive', () => {
  const { vault, view } = receiving()
  vault.enrollmentHandoffRevision = vault.enrollmentJoinRevision
  vault.enrollmentJoinRevision++
  const next = vault.enrollmentJoinRevision
  view.unmount()
  expect(vault.enrollmentJoinRevision).toBeGreaterThan(next)
})

test('Back releases an unsubmitted phrase without decrypting the invitation', async () => {
  const { vault, view, decrypt, use } = receiving()
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  await tick()
  const input = requireInputElement(
    view.getByTestId('enrollment-password-input'),
  )
  input.value = 'unsubmitted fixture phrase'
  await fireEvent.input(input)
  await fireEvent.click(view.getByTestId('join-back'))
  expect(input.value.length).toBe(0)
  expect(decrypt).not.toHaveBeenCalled()
  expect(use).not.toHaveBeenCalled()
})

test('protected receiver decrypts only after entering the phrase and submits only from the cloud action', async () => {
  const { vault, view, decrypt, use } = receiving()
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  await tick()
  const meter = view.getByTestId('setup-step-meter')
  expect(meter.querySelectorAll('.milestone')).toHaveLength(5)
  expect(meter.querySelectorAll('.done')).toHaveLength(2)
  expect(meter.querySelectorAll('.trail')).toHaveLength(4)
  const currentStep = () =>
    view
      .getByTestId('receiver-join-progress')
      .querySelector('[aria-current="step"]')?.textContent
  expect(currentStep()).toContain(vault.t(I18N_KEYS.ReceiverStepPassphrase))
  const field = view.getByTestId('enrollment-password-input')
  await fireEvent.input(field, { target: { value: 'incorrect' } })
  decrypt.mockReturnValueOnce(
    err({ translationKey: I18N_KEYS.ReceiverUnlockFailed }),
  )
  await fireEvent.click(view.getByTestId('submit-enrollment-code-btn'))
  expect(await view.findByTestId('vault-error')).toBeTruthy()
  expect(document.activeElement).toBe(field)
  expect(requireInputElement(field).value.length).toBe(0)
  expect(
    view.getByTestId('submit-enrollment-code-btn').matches(':disabled'),
  ).toBe(true)
  expect(use).not.toHaveBeenCalled()
  await fireEvent.input(field, { target: { value: 'separate phrase' } })
  await fireEvent.click(view.getByTestId('submit-enrollment-code-btn'))
  await waitFor(() =>
    expect(document.activeElement).toBe(
      view.getByTestId('receiver-connect-cloud'),
    ),
  )
  expect(currentStep()).toContain(vault.t(I18N_KEYS.ReceiverStepCloud))
  expect(use).not.toHaveBeenCalled()
  vault.isInviteBusy = true
  await tick()
  expect(view.getByTestId('join-back').matches(':disabled')).toBe(true)
  vault.isInviteBusy = false
  await tick()
  const revision = vault.enrollmentJoinRevision
  await fireEvent.click(view.getByTestId('join-back'))
  const freshField = view.getByTestId('enrollment-password-input')
  if (!(freshField instanceof HTMLInputElement))
    throw new Error('Expected a passphrase input')
  await waitFor(() => expect(document.activeElement).toBe(freshField))
  expect(freshField.value).toBe('')
  expect(vault.enrollmentJoinRevision).toBeGreaterThan(revision)
  expect(view.queryByTestId('receiver-connect-cloud')).toBeFalsy()
  expect(use).not.toHaveBeenCalled()
  await fireEvent.input(freshField, { target: { value: 'separate phrase' } })
  await fireEvent.click(view.getByTestId('submit-enrollment-code-btn'))
  await view.findByTestId('receiver-connect-cloud')
  await fireEvent.click(view.getByTestId('submit-enrollment-code-btn'))
  expect(use).toHaveBeenCalledExactlyOnceWith({
    code: 'opaque',
    password: 'separate phrase',
    keys: [],
  })
})

test.each(['wrong', 'correct', 'replaced'])(
  'paints the unlock status before checking a %s phrase and never admits from this action',
  async (outcome) => {
    const { vault, view, decrypt, use } = receiving()
    vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    await tick()
    const hold = Effect.runSync(Deferred.make<void>())
    vi.spyOn(PaintOpportunity, 'next').mockImplementation(() =>
      Effect.runPromise(Deferred.await(hold)),
    )
    if (outcome === 'wrong')
      decrypt.mockReturnValueOnce(
        err({ translationKey: I18N_KEYS.ReceiverUnlockFailed }),
      )
    const field = view.getByTestId('enrollment-password-input')
    await fireEvent.input(field, { target: { value: 'fixture words' } })
    const button = view.getByTestId('submit-enrollment-code-btn')
    button.click()
    button.click()
    await waitFor(() =>
      expect(view.getByTestId('receiver-unlock-status').textContent).toContain(
        en.login.unlocking,
      ),
    )
    expect(view.getByTestId('join-back').matches(':disabled')).toBe(true)
    expect(view.queryByTestId('receiver-connect-cloud')).toBeFalsy()
    expect(decrypt).not.toHaveBeenCalled()
    if (outcome === 'replaced') vault.enrollmentJoinRevision += 1
    Effect.runSync(Deferred.succeed(hold, void 0))
    await waitFor(() =>
      expect(view.queryByTestId('receiver-unlock-status')).toBeFalsy(),
    )
    if (outcome === 'wrong') {
      expect(view.getByRole('alert')).toBeTruthy()
      expect(document.activeElement).toBe(field)
      expect(requireInputElement(field).value.length).toBe(0)
      expect(field.getAttribute('aria-invalid')).toBe('true')
    } else if (outcome === 'correct') {
      expect(document.activeElement).toBe(
        view.getByTestId('receiver-connect-cloud'),
      )
    } else {
      expect(requireInputElement(field).value.length).toBe(0)
    }
    expect(decrypt).toHaveBeenCalledTimes(outcome === 'replaced' ? 0 : 1)
    expect(use).not.toHaveBeenCalled()
  },
)
