import { fireEvent, render, waitFor } from '@testing-library/svelte'
import { tick } from 'svelte'
import { afterEach, expect, test, vi } from 'vitest'
import LoginCreateVaultChooser from '$lib/components/login/LoginCreateVaultChooser.svelte'
import { DeviceProtectionStatus, VaultApplication } from '$app-wasm'
import AuthStorage from '$lib/components/AuthStorage.svelte'
import DeviceRecoveryAction from '$lib/components/DeviceRecoveryAction.svelte'
import { DeviceRecoveryKind } from '$lib/components/device-recovery'
import PasskeyAuthOverlay from '$lib/components/PasskeyAuthOverlay.svelte'
import { COMPACT_VIEWPORT } from '$lib/extension/installation-environment'
import { DeviceProtectionRecoveryActions } from '$lib/vault/device-protection.svelte'
import { ProviderRowFixture } from '../provider-fixtures'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { en } from '../../fixtures/locales'

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

function browser(compact: boolean) {
  const viewport = window.matchMedia(COMPACT_VIEWPORT)
  vi.spyOn(viewport, 'matches', 'get').mockReturnValue(compact)
  vi.spyOn(window, 'matchMedia').mockReturnValue(viewport)
  const confirm = vi.fn(() => false)
  vi.stubGlobal('confirm', confirm)
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(en)
  vault.isInitializing = false
  return { vault, confirm }
}

function storage(compact: boolean) {
  const { vault, confirm } = browser(compact)
  const remove = vi.fn()
  const view = render(AuthStorage, {
    vault,
    syncProviders: ['one', 'two'].map((id) =>
      ProviderRowFixture.localFolder(ProviderRowFixture.unscoped(id)),
    ),
    manualProviderSync: vault.manualProviderSync,
    isVerifying: false,
    isInitializing: false,
    loginSetup: vault.loginSetup,
    onReconnect: vi.fn(),
    onBeginSetup: vi.fn(),
    onCancelSetup: vi.fn(),
    onRemoveProvider: remove,
  })
  return { view, remove, confirm, vault }
}

test('phone storage removal requires an inline choice for the selected provider', async () => {
  const { view, remove, confirm } = storage(true)
  await fireEvent.click(view.getByTestId('remove-provider-one'))
  expect(view.queryByRole('dialog')).toBeFalsy()
  expect(view.queryByTestId('remove-provider-confirm-two')).toBeFalsy()
  await fireEvent.click(view.getByTestId('remove-provider-cancel-one'))
  expect(view.queryByTestId('remove-provider-confirm-one')).toBeFalsy()
  expect(remove).not.toHaveBeenCalled()
  await fireEvent.click(view.getByTestId('remove-provider-two'))
  await fireEvent.click(view.getByTestId('remove-provider-confirm-two'))
  expect(remove).toHaveBeenCalledExactlyOnceWith('two')
  expect(confirm).not.toHaveBeenCalled()
})

test('desktop provider removal honors the browser confirmation', async () => {
  const { view, remove, confirm } = storage(false)
  const trigger = view.getByTestId('remove-provider-one')
  await fireEvent.click(trigger)
  expect(remove).not.toHaveBeenCalled()
  confirm.mockReturnValueOnce(true)
  await fireEvent.click(trigger)
  expect(confirm).toHaveBeenCalledTimes(2)
  expect(remove).toHaveBeenCalledExactlyOnceWith('one')
})

function recovery(compact: boolean) {
  const { vault, confirm } = browser(compact)
  const reset = vi
    .spyOn(
      DeviceProtectionRecoveryActions.prototype,
      'resetDeviceProtectionForRecovery',
    )
    .mockResolvedValue()
  const view = render(DeviceRecoveryAction, {
    vault,
    recoveryAppId: 'expected-device',
    kind: DeviceRecoveryKind.Unavailable,
  })
  return { view, reset, confirm, vault }
}

test('phone recovery can be cancelled before resetting the specified identity', async () => {
  const { view, reset, confirm } = recovery(true)
  await fireEvent.click(view.getByTestId('device-protection-recovery-btn'))
  expect(view.queryByRole('dialog')).toBeFalsy()
  await fireEvent.click(view.getByTestId('device-protection-recovery-cancel'))
  expect(reset).not.toHaveBeenCalled()
  await fireEvent.click(view.getByTestId('device-protection-recovery-btn'))
  await fireEvent.click(view.getByTestId('device-protection-recovery-confirm'))
  expect(reset).toHaveBeenCalledExactlyOnceWith({
    expectedAppId: 'expected-device',
  })
  expect(confirm).not.toHaveBeenCalled()
})

test('desktop recovery honors the browser confirmation', async () => {
  const { view, reset, confirm } = recovery(false)
  const trigger = view.getByTestId('device-protection-recovery-btn')
  await fireEvent.click(trigger)
  expect(reset).not.toHaveBeenCalled()
  confirm.mockReturnValueOnce(true)
  await fireEvent.click(trigger)
  expect(confirm).toHaveBeenCalledTimes(2)
  expect(reset).toHaveBeenCalledExactlyOnceWith({
    expectedAppId: 'expected-device',
  })
})

test('phone passphrase authorization is a page and cannot be dismissed while verifying', async () => {
  const { vault } = browser(true)
  vault.deviceProtectionStatus = DeviceProtectionStatus.DevicePassphrase
  const dismiss = vi.fn()
  const ready = vi.fn()
  const view = render(PasskeyAuthOverlay, {
    vault,
    onDismiss: dismiss,
    onProtectionReady: ready,
  })
  expect(view.queryByRole('dialog')).toBeFalsy()
  expect(
    view.getByTestId('device-protection-device-passphrase-input'),
  ).toBeTruthy()
  vault.isVerifying = true
  await tick()
  const back = view.getByTestId('passkey-auth-overlay-dismiss')
  expect(back.hasAttribute('disabled')).toBe(true)
  vault.isVerifying = false
  await tick()
  await fireEvent.click(back)
  expect(dismiss).toHaveBeenCalledOnce()
  expect(ready).not.toHaveBeenCalled()
})

test.each(['terminal', 'card-stack'])(
  'phone Sentinel %s dashboard and authorization share a page host and return safely',
  async (dashboard) => {
    const { vault } = browser(true)
    const host = document.createElement('main')
    host.setAttribute('data-page-content', '')
    document.body.append(host)
    const start = vi.fn(async () => false)
    try {
      const view = render(
        LoginCreateVaultChooser,
        {
          vault,
          appKind: VaultApplication.Sentinel,
          isVerifying: false,
          isInitializing: false,
          onCreateDeviceVault: vi.fn(),
          onConnectStorage: vi.fn(),
          onStartSentinelGenesis: start,
        },
        { baseElement: host },
      )
      await fireEvent.click(view.getByTestId('get-started-path-sentinel'))
      const choice = 'sentinel-dashboard-' + dashboard
      await fireEvent.click(view.getByTestId(choice))
      const back = view.getByTestId('sentinel-dashboard-back')
      const chooser = view.getByTestId('login-create-vault-chooser')
      expect(chooser.parentElement?.parentElement).toBe(host)
      expect(view.queryByRole('dialog')).toBeFalsy()
      back.focus()
      vault.deviceProtectionStatus = DeviceProtectionStatus.DevicePassphrase
      const prompt = render(
        PasskeyAuthOverlay,
        { vault, onDismiss: vi.fn() },
        { baseElement: host },
      )
      const authorization = prompt.getByTestId('passkey-auth-overlay')
      expect(authorization.parentElement?.parentElement).toBe(host)
      expect(host.lastElementChild).toBe(authorization.parentElement)
      expect(chooser.isConnected).toBe(true)
      prompt.unmount()
      await waitFor(() => expect(document.activeElement).toBe(back))
      await fireEvent.click(back)
      await waitFor(() =>
        expect(document.activeElement).toBe(view.getByTestId(choice)),
      )
      expect(start).not.toHaveBeenCalled()
      view.unmount()
    } finally {
      host.remove()
    }
  },
)

test('a session change discards a pending provider removal', async () => {
  const { vault, view, remove } = storage(true)
  await fireEvent.click(view.getByTestId('remove-provider-one'))
  expect(view.getByTestId('remove-provider-confirm-one')).toBeTruthy()
  vault.sessionEpoch += 1
  await tick()
  expect(view.queryByTestId('remove-provider-confirm-one')).toBeFalsy()
  expect(remove).not.toHaveBeenCalled()
})

test('a session change discards pending identity recovery', async () => {
  const { vault, view, reset } = recovery(true)
  await fireEvent.click(view.getByTestId('device-protection-recovery-btn'))
  expect(view.getByTestId('device-protection-recovery-confirm')).toBeTruthy()
  vault.sessionEpoch += 1
  await tick()
  expect(view.queryByTestId('device-protection-recovery-confirm')).toBeFalsy()
  expect(reset).not.toHaveBeenCalled()
})

test('desktop passphrase authorization keeps its modal and checks cancellation while busy', async () => {
  const { vault } = browser(false)
  vault.deviceProtectionStatus = DeviceProtectionStatus.DevicePassphrase
  const dismiss = vi.fn()
  const view = render(PasskeyAuthOverlay, { vault, onDismiss: dismiss })
  const dialog = view.getByTestId('passkey-auth-overlay')
  expect(dialog).toBeInstanceOf(HTMLDialogElement)
  expect(dialog.hasAttribute('open')).toBe(true)
  vault.isVerifying = true
  await tick()
  await fireEvent(dialog, new Event('cancel', { cancelable: true }))
  expect(dismiss).not.toHaveBeenCalled()
  vault.isVerifying = false
  await tick()
  await fireEvent(dialog, new Event('cancel', { cancelable: true }))
  expect(dismiss).toHaveBeenCalledOnce()
})
