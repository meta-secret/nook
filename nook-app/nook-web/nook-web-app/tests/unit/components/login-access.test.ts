import { fireEvent, render } from '@testing-library/svelte'
import type { ComponentProps } from 'svelte'
import { expect, test, vi } from 'vitest'
import { VaultApplication } from '$app-wasm'
import LoginGate from '$lib/components/LoginGate.svelte'
import {
  IdentityDirectoryLoadKind,
  IdentityDirectorySelectionKind,
} from '$lib/components/devices-access/identity-directory-view'
import { ProviderSetupKinds } from '$lib/vault/provider-setup-kinds'
import { en } from '../../fixtures/locales'
import { ProviderDraftFixture } from '../provider-fixtures'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

type LoginProps = ComponentProps<typeof LoginGate>

enum LoginEntry {
  Welcome = 'welcome',
  Returning = 'returning',
}

function renderLogin(entry: LoginEntry) {
  const vault = VaultStateTestFixture.create()
  vi.spyOn(vault, 'showLoginVaultPicker', 'get').mockReturnValue(false)
  vault.translations = JSON.stringify(en)
  vault.identityDirectory = {
    kind: IdentityDirectoryLoadKind.Ready,
    view: {
      identities: [],
      selection: { kind: IdentityDirectorySelectionKind.Empty },
    },
  }
  const props: LoginProps = {
    vault,
    returning: entry === LoginEntry.Returning,
    appKind: VaultApplication.Simple,
    isVerifying: false,
    isInitializing: false,
    loginSetup: vault.loginSetup,
    onUnlock: vi.fn(),
    onUnlockOnCard: vi.fn(),
    onBeginSetup: vi.fn(),
    onCancelSetup: vi.fn(),
    onCreateDeviceVault: vi.fn(),
    onStartSentinelGenesis: vi.fn(async () => false),
  }
  const view = render(LoginGate, props)
  function openDrive() {
    vault.stageProviderDraft(ProviderDraftFixture.googleDriveAwaitingSignIn())
    vault.activateLoginSetup(ProviderSetupKinds.GOOGLE_DRIVE)
    const drive: LoginProps = { ...props, loginSetup: vault.loginSetup }
    return view.rerender(drive)
  }
  return { view, props, vault, openDrive }
}

test('provider setup takes over the recovery picker and follows the active operation', async () => {
  const { view, vault, props, openDrive } = renderLogin(LoginEntry.Welcome)
  vault.beginKeyringRecovery()
  vault.keyringRecoveryOpen = true
  await view.findByTestId('login-provider-setup')
  expect(view.getByTestId('login-back-to-get-started')).toBeTruthy()
  await openDrive()
  expect(view.queryByTestId('login-provider-setup')).toBeFalsy()
  expect(view.queryByTestId('login-back-to-get-started')).toBeFalsy()
  const heading: Parameters<typeof view.getByRole>[1] = {
    name: en.first_run.restore_title,
  }
  expect(view.getByRole('heading', heading)).toBeTruthy()
  expect(view.queryByText(en.auth_storage.sync_setup_desc)).toBeFalsy()

  const addProvider: LoginProps = { ...props, addProviderOpen: true }
  const connect: LoginProps = { ...addProvider, loginSetup: vault.loginSetup }
  await view.rerender(connect)
  expect(view.getByText(en.auth_storage.sync_setup_desc)).toBeTruthy()
  vault.clearLoginSetup()
  await view.rerender(addProvider)
  expect(view.getByText(en.onboarding.another_provider)).toBeTruthy()
  expect(view.queryByTestId('login-back-to-get-started')).toBeFalsy()
  expect(props.onUnlock).not.toHaveBeenCalled()
  expect(props.onCreateDeviceVault).not.toHaveBeenCalled()
})

test('guided restore goes back through provider selection to the returning user routes', async () => {
  const { view, vault, props, openDrive } = renderLogin(LoginEntry.Returning)
  await fireEvent.click(view.getByTestId('login-connect-storage-btn'))
  await fireEvent.click(view.getByTestId('provider-option-oauth-file'))
  expect(props.onBeginSetup).toHaveBeenCalledWith(
    ProviderSetupKinds.GOOGLE_DRIVE,
  )
  await openDrive()
  expect(view.queryByTestId('login-provider-setup')).toBeFalsy()
  await fireEvent.click(view.getByTestId('cancel-provider-setup'))
  expect(props.onCancelSetup).toHaveBeenCalledOnce()
  vault.clearLoginSetup()
  await view.rerender(props)
  expect(view.getByTestId('login-provider-setup')).toBeTruthy()
  await fireEvent.click(view.getByTestId('login-back-to-get-started'))
  expect(view.getByTestId('login-connect-storage-btn')).toBe(
    document.activeElement,
  )
  expect(vault.keyringRecoveryOpen).toBe(false)
  expect(vault.keyringRecoveryActive).toBe(false)
  expect(props.onUnlock).not.toHaveBeenCalled()
  expect(props.onCreateDeviceVault).not.toHaveBeenCalled()
})
