import { fireEvent, render, waitFor, within } from '@testing-library/svelte'
import { afterEach, expect, test, vi } from 'vitest'
import { DeviceMode, DeviceProtectionStatus } from '$app-wasm'
import FirstRunProtectStep from '$lib/components/login/FirstRunProtectStep.svelte'
import FirstRunVaultStep from '$lib/components/login/FirstRunVaultStep.svelte'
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
  frame = DeviceProtectionGateFrame.Onboarding,
) {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(locale)
  vault.deviceProtectionStatus = status
  const ready = vi.fn()
  const view = render(DeviceProtectionGate, {
    vault,
    frame,
    creationOnly: false,
    initializeSession: true,
    recoveryAppId: '',
    onBeforeProtectionAction: vi.fn(),
    onProtectionReady: ready,
  })
  return { vault, view, ready }
}

test.each([en, ru])(
  'local device setup marks the displayed part without adding another navigation control',
  async (locale) => {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(locale)
    vault.deviceProtectionStatus = DeviceProtectionStatus.Missing
    const protect = render(FirstRunProtectStep, { vault, onBack: vi.fn() })
    const progress = protect.getByRole('list', {
      name: locale.first_run.guide.local_access,
    })
    const first = within(progress).getByRole('listitem', { current: 'step' })
    const upcoming = within(progress).getAllByRole('listitem', {
      current: false,
    })
    expect(upcoming).toHaveLength(1)
    expect(first.getAttribute('aria-current')).toBe('step')
    expect(first.textContent).toContain(locale.first_run.guide.protect_device)
    expect(upcoming[0]?.textContent).toContain(
      locale.first_run.guide.choose_storage,
    )
    expect(
      within(progress).queryByText('(' + locale.first_run.guide.complete + ')'),
    ).toBeFalsy()
    vault.isVerifying = true
    await waitFor(() =>
      expect(first.textContent).toContain(locale.device_protection.authorizing),
    )
    vault.isVerifying = false
    expect(progress.querySelector('a, button, [tabindex]')).toBeFalsy()

    vault.deviceProtectionStatus = DeviceProtectionStatus.PinSetup
    vault.errorMsg = locale.device_protection.not_found_title
    await waitFor(() => expect(protect.getByRole('alert')).toBeTruthy())
    expect(first.getAttribute('aria-current')).toBe('step')

    vault.firstRunEmptyDriveToken = 'staged'
    await waitFor(() =>
      expect(protect.queryByTestId('local-setup-progress')).toBeFalsy(),
    )
    protect.unmount()
    vault.firstRunEmptyDriveToken = ''
    vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    vault.isInitializing = false
    vault.errorMsg = ''
    const naming = render(FirstRunVaultStep, { vault })
    await fireEvent.input(naming.getByRole('textbox'), {
      target: { value: 'My unfinished name' },
    })
    await fireEvent.click(naming.getByTestId('setup-local-back'))
    expect(naming.getByTestId('setup-local-review-title').textContent).toBe(
      locale.first_run.protection_ready,
    )
    expect(naming.queryByTestId('device-protection-gate')).toBeFalsy()
    await fireEvent.click(naming.getByTestId('setup-local-continue'))
    expect(document.activeElement).toBe(
      naming.getByDisplayValue('My unfinished name'),
    )
    const namedProgress = naming.getByRole('list', {
      name: locale.first_run.guide.local_access,
    })
    const [done, next] = within(namedProgress).getAllByRole('listitem', {
      current: false,
    })
    const current = within(namedProgress).getByRole('listitem', {
      current: 'step',
    })
    expect(done?.textContent).toContain(locale.first_run.guide.complete)
    expect(next?.textContent).toContain(locale.first_run.guide.ready_device)
    expect(next?.textContent).not.toContain(locale.first_run.guide.complete)
    expect(current.getAttribute('aria-current')).toBe('step')
    expect(current.textContent).toContain(locale.first_run.vault_create)
    expect(
      naming.getByRole('button', { name: locale.first_run.vault_create }),
    ).toBeTruthy()
    vault.isVerifying = true
    await waitFor(() =>
      expect(current.textContent).toContain(locale.login.creating_vault),
    )
    expect(current.textContent).not.toContain(locale.first_run.guide.complete)
  },
)

test.each([en, ru])(
  'the sender offers authentication first and can retry without starting enrollment',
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
    const { view, ready } = dock(
      DeviceProtectionStatus.Missing,
      locale,
      DeviceProtectionGateFrame.FirstRun,
    )
    expect(view.queryByTestId('device-protection-title')).toBeFalsy()
    expect(view.queryByTestId('device-protection-step')).toBeFalsy()
    const existing = view.getByRole('button', {
      name: locale.device_protection.existing_passkey_action,
      description: locale.device_protection.existing_passkey_hint,
    })
    const register = view.getByRole('button', {
      name: locale.device_protection.new_passkey_alternative_action,
    })
    expect(view.queryByTestId('device-protection-options')).toBeFalsy()
    expect(view.queryByTestId('device-protection-enrollment-form')).toBeFalsy()
    expect(existing.classList.contains('device-setup-primary')).toBe(true)
    expect(register.classList.contains('device-setup-secondary')).toBe(true)
    const divider = view.getByText(locale.first_run.or)
    expect(
      existing.compareDocumentPosition(divider) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    expect(
      divider.compareDocumentPosition(register) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    expect(create).not.toHaveBeenCalled()
    expect(register.getAttribute('aria-expanded')).toBe('false')
    await fireEvent.click(register)
    expect(register.getAttribute('aria-expanded')).toBe('true')
    expect(
      view.getByTestId('device-protection-options-toggle').textContent?.trim(),
    ).toBe(locale.device_protection.options)
    expect(register.getAttribute('aria-controls')).toBe(
      view.getByRole('form').id,
    )
    expect(
      view.getByRole('button', {
        name: locale.device_protection.existing_passkey_action,
      }),
    ).toBe(existing)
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

test('a pending sender passkey request announces progress and disables both choices', async () => {
  const { vault, view } = dock(
    DeviceProtectionStatus.Missing,
    en,
    DeviceProtectionGateFrame.FirstRun,
  )
  const disclosure = view.getByTestId('device-protection-create-new-choice')
  await fireEvent.click(disclosure)
  vault.isVerifying = true
  expect((await view.findByRole('status')).textContent).toContain(
    en.device_protection.authorizing,
  )
  expect(disclosure.hasAttribute('disabled')).toBe(true)
  expect(
    view
      .getByTestId('device-protection-use-existing-choice')
      .hasAttribute('disabled'),
  ).toBe(true)
  expect(
    view.getByTestId('device-protection-setup-btn').hasAttribute('disabled'),
  ).toBe(true)
  vault.isVerifying = false
  await waitFor(() => expect(view.queryByRole('status')).toBeFalsy())
})

test('the receiving device offers creation first and keeps reuse immediately available', async () => {
  const { view } = dock()
  expect(view.queryByText(en.first_run.or)).toBeFalsy()
  const create = view.getByTestId('device-protection-create-new-choice')
  expect(create.classList.contains('device-setup-primary')).toBe(true)
  expect(
    view.getByRole('button', { name: en.first_run.guide.use_existing_passkey }),
  ).toBeTruthy()
  expect(view.queryByTestId('device-protection-options')).toBeFalsy()
  await fireEvent.click(create)
  expect(view.getByTestId('device-protection-enrollment-form')).toBeTruthy()
  expect(
    view.getByTestId('device-protection-options').hasAttribute('open'),
  ).toBe(false)
  await fireEvent.click(view.getByRole('button', { name: en.common.cancel }))
  await waitFor(() =>
    expect(document.activeElement).toBe(
      view.getByTestId('device-protection-create-new-choice'),
    ),
  )
})

test('enrollment focuses confirmation and keeps advanced protection choices available', async () => {
  const create = vi
    .spyOn(DeviceProtectionActions.prototype, 'setupDeviceProtection')
    .mockResolvedValue(DeviceProtectionActionOutcome.Ready)
  const { view, ready } = dock(
    DeviceProtectionStatus.Missing,
    en,
    DeviceProtectionGateFrame.FirstRun,
  )
  await fireEvent.click(view.getByTestId('device-protection-create-new-choice'))
  await waitFor(() =>
    expect(document.activeElement).toBe(
      view.getByTestId('device-protection-setup-btn'),
    ),
  )
  const options = view.getByTestId('device-protection-options')
  const summary = view.getByTestId('device-protection-options-toggle')
  expect(summary.textContent?.trim()).toBe(en.device_protection.options)
  expect(options.hasAttribute('open')).toBe(false)
  await fireEvent.click(summary)
  expect(options.hasAttribute('open')).toBe(true)
  expect(
    view
      .getByTestId('device-protection-setup-btn')
      .hasAttribute('aria-describedby'),
  ).toBe(false)
  expect(create).not.toHaveBeenCalled()
  await fireEvent.click(
    view.getByRole('radio', {
      name: new RegExp(en.device_protection.mode_anti_hacker_title),
    }),
  )
  await fireEvent.input(view.getByTestId('device-protection-label-input'), {
    target: { value: 'Travel laptop' },
  })
  await fireEvent.click(summary)
  await waitFor(() => {
    const confirmation = view.getByTestId('device-protection-setup-btn')
    const noteId = confirmation.getAttribute('aria-describedby')
    expect(document.getElementById(noteId || '')?.textContent).toContain(
      en.device_protection.mode_anti_hacker_description,
    )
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
  await fireEvent.click(view.getByTestId('device-protection-create-new-choice'))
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
