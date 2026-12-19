import { expectDiagramTitle } from './setup-diagram-title'
import { fireEvent, render } from '@testing-library/svelte'
import type { ComponentProps } from 'svelte'
import { expect, test, vi } from 'vitest'
import { VaultApplication } from '$app-wasm'
import LoginGate from '$lib/components/LoginGate.svelte'
import {
  KeyringDirectoryLoadKind,
  KeyringDirectorySelectionKind,
} from '$lib/components/devices-access/keyring-directory-view'
import { ProviderSetupKinds } from '$lib/vault/provider-setup-kinds'
import { en } from '../../fixtures/locales'
import { ProviderDraftFixture } from '../provider-fixtures'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

type LoginProps = ComponentProps<typeof LoginGate>

enum LoginEntry {
  Welcome = 'welcome',
  Returning = 'returning',
}

class LoginFixture {
  readonly vault = VaultStateTestFixture.create()
  readonly props: LoginProps
  readonly view

  constructor(entry: LoginEntry) {
    const { vault } = this
    vi.spyOn(vault, 'showLoginVaultPicker', 'get').mockReturnValue(false)
    vault.translations = JSON.stringify(en)
    vault.keyringDirectory = {
      kind: KeyringDirectoryLoadKind.Ready,
      view: {
        keyrings: [],
        selection: { kind: KeyringDirectorySelectionKind.Empty },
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
    this.props = props
    this.view = render(LoginGate, props)
  }

  openDrive() {
    const { vault, props } = this
    vault.stageProviderDraft(ProviderDraftFixture.googleDriveAwaitingSignIn())
    vault.activateLoginSetup(ProviderSetupKinds.GOOGLE_DRIVE)
    const drive: LoginProps = { ...props, loginSetup: vault.loginSetup }
    return this.view.rerender(drive)
  }
}

test('provider setup takes over the recovery picker and follows the active operation', async () => {
  const login = new LoginFixture(LoginEntry.Welcome)
  const { view, vault, props } = login
  vault.beginKeyringRecovery()
  vault.keyringRecoveryOpen = true
  await view.findByTestId('login-provider-setup')
  expect(view.getByTestId('login-back-to-get-started')).toBeTruthy()
  await login.openDrive()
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
  const login = new LoginFixture(LoginEntry.Returning)
  const { view, vault, props } = login
  await fireEvent.click(view.getByTestId('login-connect-storage-btn'))
  expectDiagramTitle(view.getByTestId('setup-diagram'), en.first_run.title)
  await fireEvent.click(view.getByTestId('provider-option-oauth-file'))
  expect(props.onBeginSetup).toHaveBeenCalledWith(
    ProviderSetupKinds.GOOGLE_DRIVE,
  )
  await login.openDrive()
  expectDiagramTitle(view.getByTestId('setup-diagram'), en.first_run.title)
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
