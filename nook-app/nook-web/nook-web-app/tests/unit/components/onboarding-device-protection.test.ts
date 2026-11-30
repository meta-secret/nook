import { fireEvent, render, waitFor } from '@testing-library/svelte'
import { afterEach, expect, test, vi } from 'vitest'
import { DeviceMode, DeviceProtectionStatus } from '$app-wasm'
import DeviceProtectionGate from '$lib/components/DeviceProtectionGate.svelte'
import { DeviceProtectionGateFrame } from '$lib/components/device-protection-gate-state'
import {
  DeviceProtectionActions,
  DeviceProtectionRecoveryActions,
  DeviceProtectionActionOutcome,
} from '$lib/vault/device-protection.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import en from '../../../../../nook-platform/nook-app-common/locales/en.json' with { type: 'json' }
import ru from '../../../../../nook-platform/nook-app-common/locales/ru.json' with { type: 'json' }

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function dock(
  status: DeviceProtectionStatus = DeviceProtectionStatus.Missing,
  locale = en,
  reuseInOptions = false,
) {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(locale)
  vault.deviceProtectionStatus = status
  const ready = vi.fn()
  const view = render(DeviceProtectionGate, {
    vault,
    frame: DeviceProtectionGateFrame.Onboarding,
    creationOnly: false,
    reuseInOptions,
    initializeSession: true,
    recoveryAppId: '',
    onBeforeProtectionAction: vi.fn(),
    onProtectionReady: ready,
  })
  return { vault, view, ready }
}

test.each([en, ru])(
  'the sender creates a passkey or opens options to use and retry an existing passkey',
  async (locale) => {
    const create = vi
      .spyOn(DeviceProtectionActions.prototype, 'setupDeviceProtection')
      .mockResolvedValue(DeviceProtectionActionOutcome.Ready)
    const use = vi
      .spyOn(
        DeviceProtectionActions.prototype,
        'recoverDeviceProtectionWithPasskey',
      )
      .mockResolvedValueOnce(DeviceProtectionActionOutcome.PasskeyNotAllowed)
      .mockResolvedValueOnce(DeviceProtectionActionOutcome.Ready)
    const { view, ready } = dock(DeviceProtectionStatus.Missing, locale, true)
    expect(view.queryByTestId('device-protection-title')).toBeFalsy()
    expect(view.queryByTestId('device-protection-step')).toBeFalsy()
    const primary = view.getByRole('button', {
      name: locale.device_protection.new_passkey_alternative_action,
    })
    const options = view.getByTestId('device-protection-options')
    expect(options.hasAttribute('open')).toBe(false)
    expect(options.contains(primary)).toBe(false)
    await fireEvent.click(view.getByTestId('device-protection-options-toggle'))
    const existing = view.getByRole('button', {
      name: locale.first_run.guide.use_existing_passkey,
    })
    expect(options.contains(existing)).toBe(true)
    expect(primary.classList.contains('device-setup-primary')).toBe(true)
    expect(existing.classList.contains('device-setup-secondary')).toBe(true)
    expect(create).not.toHaveBeenCalled()
    await fireEvent.click(existing)
    await waitFor(() => expect(document.activeElement).toBe(existing))
    expect(view.getByRole('alert').textContent).toContain(
      locale.device_protection.not_found_title,
    )
    expect(ready).not.toHaveBeenCalled()
    expect(create).not.toHaveBeenCalled()
    await fireEvent.click(existing)
    expect(use).toHaveBeenCalledTimes(2)
    expect(ready).toHaveBeenCalledOnce()
    expect(create).not.toHaveBeenCalled()
  },
)

test('closing sender options during discovery returns focus to the summary after cancellation', async () => {
  const { view } = dock(DeviceProtectionStatus.Missing, en, true)
  const summary = view.getByTestId('device-protection-options-toggle')
  vi.spyOn(
    DeviceProtectionActions.prototype,
    'recoverDeviceProtectionWithPasskey',
  ).mockImplementation(async () => {
    await fireEvent.click(summary)
    return DeviceProtectionActionOutcome.PasskeyNotAllowed
  })
  await fireEvent.click(summary)
  await fireEvent.click(
    view.getByTestId('device-protection-use-existing-choice'),
  )
  await waitFor(() => expect(document.activeElement).toBe(summary))
  expect(
    view.getByTestId('device-protection-options').hasAttribute('open'),
  ).toBe(false)
})

test('receivers see the reuse action without opening options', () => {
  const { view } = dock()
  const options = view.getByTestId('device-protection-options')
  const reuse = view.getByRole('button', {
    name: en.first_run.guide.use_existing_passkey,
  })
  expect(options.contains(reuse)).toBe(false)
  expect(options.hasAttribute('open')).toBe(false)
})

test('creation uses the explicit mode and name from Passkey options', async () => {
  const create = vi
    .spyOn(DeviceProtectionActions.prototype, 'setupDeviceProtection')
    .mockResolvedValue(DeviceProtectionActionOutcome.Ready)
  const { view, ready } = dock()
  const options = view.getByTestId('device-protection-options')
  expect(options.hasAttribute('open')).toBe(false)
  await fireEvent.click(view.getByTestId('device-protection-options-toggle'))
  await fireEvent.click(
    view.getByRole('radio', {
      name: new RegExp(en.device_protection.mode_anti_hacker_title),
    }),
  )
  await fireEvent.input(view.getByTestId('device-protection-label-input'), {
    target: { value: 'Travel laptop' },
  })
  await fireEvent.click(view.getByTestId('device-protection-setup-btn'))
  expect(create).toHaveBeenCalledExactlyOnceWith({
    passkeyLabel: 'Travel laptop',
    deviceMode: DeviceMode.AntiHacker,
    initializeSession: true,
  })
  expect(ready).toHaveBeenCalledOnce()
})

test('a locally registered passkey unlocks the original credential and keeps reset behind its existing confirmation', async () => {
  const open = vi
    .spyOn(DeviceProtectionActions.prototype, 'unlockDeviceProtection')
    .mockResolvedValue(DeviceProtectionActionOutcome.Ready)
  const create = vi.spyOn(
    DeviceProtectionActions.prototype,
    'setupDeviceProtection',
  )
  const { view, ready } = dock(DeviceProtectionStatus.Passkey)
  expect(view.queryByTestId('device-protection-setup-btn')).toBeFalsy()
  const recovery = view.getByTestId('device-recovery')
  expect(recovery.hasAttribute('open')).toBe(false)
  const confirm = vi.fn(() => false)
  vi.stubGlobal('confirm', confirm)
  const reset = vi.spyOn(
    DeviceProtectionRecoveryActions.prototype,
    'resetDeviceProtectionForRecovery',
  )
  await fireEvent.click(view.getByText(en.device_protection.recovery_action))
  expect(recovery.hasAttribute('open')).toBe(true)
  await fireEvent.click(view.getByTestId('device-protection-recovery-btn'))
  expect(confirm).toHaveBeenCalledWith(en.device_protection.recovery_confirm)
  expect(reset).not.toHaveBeenCalled()
  await fireEvent.click(
    view.getByRole('button', { name: en.first_run.guide.unlock_passkey }),
  )
  expect(open).toHaveBeenCalledExactlyOnceWith({ initializeSession: true })
  expect(create).not.toHaveBeenCalled()
  expect(ready).toHaveBeenCalledOnce()
})

test('an unsupported passkey offers the PIN form and submits the entered values to native protection', async () => {
  const { vault, view, ready } = dock()
  vi.spyOn(
    DeviceProtectionActions.prototype,
    'setupDeviceProtection',
  ).mockImplementation(async () => {
    vault.deviceProtectionStatus = DeviceProtectionStatus.PinSetup
    return DeviceProtectionActionOutcome.Incomplete
  })
  const pin = vi
    .spyOn(DeviceProtectionActions.prototype, 'setupPinDeviceProtection')
    .mockResolvedValue(DeviceProtectionActionOutcome.Ready)
  await fireEvent.click(view.getByTestId('device-protection-setup-btn'))
  expect(ready).not.toHaveBeenCalled()
  await waitFor(() =>
    expect(document.activeElement).toBe(
      view.getByTestId('device-protection-pin-input'),
    ),
  )
  await fireEvent.input(view.getByTestId('device-protection-pin-input'), {
    target: { value: 'test-PIN' },
  })
  await fireEvent.input(view.getByTestId('device-protection-pin-confirm'), {
    target: { value: 'test-PIN' },
  })
  await fireEvent.click(view.getByTestId('device-protection-pin-setup-btn'))
  expect(pin).toHaveBeenCalledExactlyOnceWith({
    pin: 'test-PIN',
    confirmPin: 'test-PIN',
    initializeSession: true,
  })
  expect(ready).toHaveBeenCalledOnce()
})

test('an existing PIN offers a single unlock field without passkey registration', async () => {
  const pin = vi
    .spyOn(DeviceProtectionActions.prototype, 'unlockPinDeviceProtection')
    .mockResolvedValue(DeviceProtectionActionOutcome.Ready)
  const { view, ready } = dock(DeviceProtectionStatus.Pin)
  expect(view.queryByTestId('device-protection-pin-confirm')).toBeFalsy()
  expect(view.queryByTestId('device-protection-setup-btn')).toBeFalsy()
  await fireEvent.input(
    view.getByTestId('device-protection-pin-unlock-input'),
    { target: { value: 'test-PIN' } },
  )
  await fireEvent.click(view.getByTestId('device-protection-pin-unlock-btn'))
  expect(pin).toHaveBeenCalledExactlyOnceWith({
    pin: 'test-PIN',
    initializeSession: true,
  })
  expect(ready).toHaveBeenCalledOnce()
})
