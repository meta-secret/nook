import { fireEvent, render, waitFor, within } from '@testing-library/svelte'
import type { ComponentProps } from 'svelte'
import { afterEach, expect, test, vi } from 'vitest'
import { DeviceProtectionStatus } from '$app-wasm'
import LoginVaultNameForm from '$lib/components/login/LoginVaultNameForm.svelte'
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
import { en, ru } from '../../fixtures/locales'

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

test.each([true, false])(
  'the vault name field forwards edits and submits once on Enter (onboarding %s)',
  async (onboarding) => {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(en)
    const onCreate = vi.fn()
    const onNameChange = vi.fn()
    const props: ComponentProps<typeof LoginVaultNameForm> = {
      vault,
      onboarding,
      isVerifying: false,
      isInitializing: false,
      submitLabel: en.first_run.vault_create,
      onCreate,
      onNameChange,
    }
    const view = render(LoginVaultNameForm, props)
    const nameField: Parameters<typeof view.getByRole>[1] = {
      name: en.login.vault_name_label,
    }
    const createAction: Parameters<typeof view.getByRole>[1] = {
      name: en.first_run.vault_create,
    }
    const name = view.getByRole('textbox', nameField)
    const submit = view.getByRole('button', createAction)
    const enter: KeyboardEventInit = { key: 'Enter' }
    const edit: Parameters<typeof fireEvent.input>[1] = {
      target: { value: ' Work ' },
    }
    expect(name.getAttribute('maxlength')).toBe('64')
    expect(submit.hasAttribute('disabled')).toBe(true)
    await fireEvent.keyDown(name, enter)
    expect(onCreate).not.toHaveBeenCalled()
    await fireEvent.input(name, edit)
    expect(onNameChange).toHaveBeenCalledExactlyOnceWith(' Work ')
    expect(submit.hasAttribute('disabled')).toBe(false)
    await fireEvent.keyDown(name, enter)
    expect(onCreate).toHaveBeenCalledExactlyOnceWith('Work')
  },
)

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
    expect(upcoming).toHaveLength(2)
    expect(first.getAttribute('aria-current')).toBe('step')
    expect(first.textContent).toContain(locale.first_run.guide.protect_device)
    expect(upcoming[0]?.textContent).toContain(locale.first_run.guide.extension)
    expect(upcoming[1]?.textContent).toContain(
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
  'the sender offers creation first and can retry explicit authentication without enrolling',
  async (locale) => {
    const create = vi
      .spyOn(DeviceProtectionActions.prototype, 'setupDeviceProtection')
      .mockResolvedValue(DeviceProtectionActionOutcome.Ready)
    const use = vi
      .spyOn(DeviceProtectionActions.prototype, 'setupLocalDeviceWithPasskey')
      .mockResolvedValueOnce(DeviceProtectionActionOutcome.PasskeyNotAllowed)
      .mockResolvedValueOnce(DeviceProtectionActionOutcome.Ready)
    const { view, ready } = dock(
      DeviceProtectionStatus.Missing,
      locale,
      DeviceProtectionGateFrame.FirstRun,
    )
    expect(view.queryByTestId('device-protection-title')).toBeFalsy()
    expect(view.queryByTestId('device-protection-step')).toBeFalsy()
    const register = view.getByRole('button', {
      name: locale.device_protection.setup_action,
      description: [
        locale.device_protection.first_run_create_hint,
        locale.receiver.add_new_device_hint,
      ].join(' '),
    })
    const existing = view.getByRole('button', {
      name: locale.device_protection.existing_passkey_alternative_action,
      description: locale.device_protection.first_run_existing_hint,
    })
    expect(register).toBeInstanceOf(HTMLButtonElement)
    expect(existing).toBeInstanceOf(HTMLButtonElement)
    const divider = view.getByText(locale.first_run.or)
    expect(
      register.compareDocumentPosition(divider) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    expect(
      divider.compareDocumentPosition(existing) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    register.focus()
    existing.focus()
    expect(use).not.toHaveBeenCalled()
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
  vault.isVerifying = true
  expect((await view.findByRole('status')).textContent).toContain(
    en.device_protection.authorizing,
  )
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
  await waitFor(() =>
    expect(document.activeElement).toBe(
      view.getByTestId('device-protection-setup-btn'),
    ),
  )
  await fireEvent.click(view.getByRole('button', { name: en.common.cancel }))
  await waitFor(() =>
    expect(document.activeElement).toBe(
      view.getByTestId('device-protection-create-new-choice'),
    ),
  )
})

test('empty Drive setup uses an existing passkey for a new local key without recovering an old key', async () => {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(en)
  vault.deviceProtectionStatus = DeviceProtectionStatus.Missing
  vault.firstRunEmptyDriveToken = 'staged'
  const recover = vi
    .spyOn(
      DeviceProtectionActions.prototype,
      'recoverDeviceProtectionWithPasskey',
    )
    .mockResolvedValue(DeviceProtectionActionOutcome.Ready)
  const setup = vi
    .spyOn(DeviceProtectionActions.prototype, 'setupLocalDeviceWithPasskey')
    .mockResolvedValue(DeviceProtectionActionOutcome.Ready)
  const view = render(FirstRunProtectStep, { vault, onBack: vi.fn() })
  expect(setup).not.toHaveBeenCalled()
  await fireEvent.click(
    view.getByTestId('device-protection-use-existing-choice'),
  )
  await waitFor(() => expect(setup).toHaveBeenCalledOnce())
  expect(recover).not.toHaveBeenCalled()
})

test('creating a device key needs explicit confirmation without mode or label fields', async () => {
  const create = vi
    .spyOn(DeviceProtectionActions.prototype, 'setupDeviceProtection')
    .mockResolvedValue(DeviceProtectionActionOutcome.Ready)
  const authenticate = vi.spyOn(
    DeviceProtectionActions.prototype,
    'setupLocalDeviceWithPasskey',
  )
  const { view, ready } = dock(
    DeviceProtectionStatus.Missing,
    en,
    DeviceProtectionGateFrame.FirstRun,
  )
  expect(view.queryByTestId('device-protection-label-input')).toBeFalsy()
  expect(view.queryByTestId('mode-group-device')).toBeFalsy()
  expect(create).not.toHaveBeenCalled()
  expect(authenticate).not.toHaveBeenCalled()
  await fireEvent.click(view.getByTestId('device-protection-setup-btn'))
  expect(create).toHaveBeenCalledExactlyOnceWith({
    initializeSession: true,
  })
  expect(authenticate).not.toHaveBeenCalled()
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
  const reset = vi
    .spyOn(
      DeviceProtectionRecoveryActions.prototype,
      'resetDeviceProtectionForRecovery',
    )
    .mockResolvedValue()
  await fireEvent.click(view.getByText(en.device_protection.recovery_action))
  expect(recovery.hasAttribute('open')).toBe(true)
  expect(recovery.textContent).toContain(en.device_protection.recovery_removes)
  expect(recovery.textContent).toContain(en.device_protection.recovery_keeps)
  // Opening the setup panel is the deliberate step; its button resets at once.
  await fireEvent.click(view.getByTestId('device-protection-recovery-btn'))
  expect(confirm).not.toHaveBeenCalled()
  expect(reset).toHaveBeenCalledOnce()
  await fireEvent.click(
    view.getByRole('button', { name: en.first_run.guide.unlock_passkey }),
  )
  expect(open).toHaveBeenCalledExactlyOnceWith({ initializeSession: true })
  expect(create).not.toHaveBeenCalled()
  expect(ready).toHaveBeenCalledOnce()
})

test.each([en, ru])(
  'unsupported passkeys leave setup open with guidance and no password form',
  async (locale) => {
    const { vault, view, ready } = dock(DeviceProtectionStatus.Missing, locale)
    const create = vi
      .spyOn(DeviceProtectionActions.prototype, 'setupDeviceProtection')
      .mockImplementation(async () => {
        vault.errorMsg = locale.device_protection.passkey_unlock_unavailable
        return DeviceProtectionActionOutcome.Incomplete
      })
    await fireEvent.click(
      view.getByTestId('device-protection-create-new-choice'),
    )
    await fireEvent.click(view.getByTestId('device-protection-setup-btn'))
    expect(create).toHaveBeenCalledOnce()
    expect(ready).not.toHaveBeenCalled()
    expect(view.getByRole('alert').textContent).toContain(
      locale.device_protection.passkey_unlock_unavailable,
    )
    expect(
      view.container.querySelectorAll('input[type="password"]'),
    ).toHaveLength(0)
    expect(view.getByTestId('device-protection-setup-btn')).toBeTruthy()
  },
)

test('an interrupted passkey unlock can be retried without creating a new key', async () => {
  const unlock = vi
    .spyOn(DeviceProtectionActions.prototype, 'unlockDeviceProtection')
    .mockResolvedValueOnce(DeviceProtectionActionOutcome.Incomplete)
    .mockResolvedValueOnce(DeviceProtectionActionOutcome.Ready)
  const { view, ready } = dock(DeviceProtectionStatus.Passkey)
  await fireEvent.click(view.getByTestId('device-protection-unlock-btn'))
  expect(ready).not.toHaveBeenCalled()
  expect(view.queryByTestId('device-protection-setup-btn')).toBeFalsy()
  await fireEvent.click(view.getByTestId('device-protection-unlock-btn'))
  expect(unlock).toHaveBeenCalledTimes(2)
  expect(ready).toHaveBeenCalledOnce()
})

test('adding a keyring offers a separate passkey beside an existing one', () => {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(en)
  vault.deviceProtectionStatus = DeviceProtectionStatus.Passkey
  const props: ComponentProps<typeof DeviceProtectionGate> = {
    vault,
    creationOnly: true,
    frame: DeviceProtectionGateFrame.Embedded,
    initializeSession: false,
    recoveryAppId: '',
    onBeforeProtectionAction: vi.fn(),
    onProtectionReady: vi.fn(),
  }
  const view = render(DeviceProtectionGate, props)
  expect(view.getByTestId('device-protection-setup-btn')).toBeTruthy()
  expect(view.queryByTestId('device-protection-unlock-btn')).toBeFalsy()
})
