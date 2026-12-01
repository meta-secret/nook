import { fireEvent, render, waitFor, within } from '@testing-library/svelte'
import { tick } from 'svelte'
import { test, expect, vi } from 'vitest'
import {
  assess_identity_health,
  DeviceProtectionStatus,
  NookBrowserExtensionInstallation,
  NookBrowserExtensionMembership,
  NookIdentityLocalAccessKind,
  VaultApplication,
} from '$app-wasm'
import { IdentityControlViewKind } from '$lib/vault/identity-control.svelte'
import type { IdentityVaultView } from '$app-wasm'
import LoginGate from '$lib/components/LoginGate.svelte'
import {
  IdentityDirectoryLoadKind,
  IdentityDirectorySelectionKind,
} from '$lib/components/devices-access/identity-directory-view'
import { FirstRunStage, WorkspaceSection } from '$lib/vault/state/ui.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

function renderReturningDevice(
  vaults: IdentityVaultView[],
  section = WorkspaceSection.Identities,
) {
  const vault = VaultStateTestFixture.create()
  vi.spyOn(vault, 'showLoginVaultPicker', 'get').mockReturnValue(false)
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  vault.workspaceSection = section
  const identityId = 'idn_personal'
  vault.identityDirectory = {
    kind: IdentityDirectoryLoadKind.Ready,
    view: {
      selection: { kind: IdentityDirectorySelectionKind.Selected, identityId },
      identities: [
        {
          identityId,
          localAccess: NookIdentityLocalAccessKind.CurrentBrowser,
          words: [],
          label: 'Personal',
          vaults: [],
          members: [],
        },
      ],
    },
  }
  vault.identityControl.view = {
    kind: IdentityControlViewKind.Ready,
    snapshot: {
      identityId,
      identityLabel: 'Personal',
      standing: 'member',
      members: [],
      devices: [],
      deviceCount: 1,
      extensionOnThisDevice: 'notJoined',
      joinRequests: [],
      mounts: [],
      recoveryPassphrases: [],
      vaults,
    },
  }
  const onCreateDeviceVault = vi.fn()
  const view = render(LoginGate, {
    vault,
    appKind: VaultApplication.Simple,
    loginSetup: vault.loginSetup,
    identityHealth: assess_identity_health(
      0,
      0,
      1,
      0,
      NookBrowserExtensionInstallation.NotOffered,
      NookBrowserExtensionMembership.NotJoined,
    ),
    isVerifying: false,
    isInitializing: false,
    onUnlock: vi.fn(),
    onUnlockOnCard: vi.fn(),
    onBeginSetup: vi.fn(),
    onCancelSetup: vi.fn(),
    onCreateDeviceVault,
    onStartSentinelGenesis: vi.fn(),
  })

  return { view, vault, onCreateDeviceVault }
}

test('a receiver sees its granted vault before the first local download', () => {
  const { view } = renderReturningDevice(
    [
      {
        storeId: 'store_existing',
        grantedToCurrentInstallation: true,
        membersMissingDek: [],
      },
    ],
    WorkspaceSection.Setup,
  )
  expect(view.queryByTestId('setup-resume-vault')).toBeFalsy()
  expect(view.getByTestId('identity-vault-row')).toBeTruthy()
})

test('an open management checklist survives unlock and the signed vault list arriving', async () => {
  const { view, vault } = renderReturningDevice([])
  const signed = vault.identityControl.view
  vault.deviceProtectionStatus = DeviceProtectionStatus.Passkey
  vault.identityControl.view = { kind: IdentityControlViewKind.Loading }
  await tick()
  expect(view.queryByTestId('setup-manage-vaults')).toBeFalsy()
  const card = view.getByTestId('identity-card')

  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  await tick()
  await fireEvent.click(view.getByTestId('identity-protection-toggle'))
  const action = view.getByTestId('identity-protection-action')
  vault.identityControl.view = signed
  await tick()

  expect(view.getByTestId('identity-card')).toBe(card)
  expect(view.getByTestId('identity-protection-action')).toBe(action)
  expect(view.queryByTestId('setup-resume-vault')).toBeFalsy()
  expect(action.closest('[hidden]')).toBeFalsy()
})

test('a returning device can finish the vault it stopped short of creating', async () => {
  const { view, vault, onCreateDeviceVault } = renderReturningDevice(
    [],
    WorkspaceSection.Setup,
  )
  expect(view.queryByTestId('setup-manage-vaults')).toBeFalsy()
  expect(view.queryByTestId('identity-card')).toBeFalsy()
  const progress = within(view.getByTestId('local-setup-progress'))
  expect(progress.getAllByRole('listitem')).toHaveLength(3)
  expect(
    progress.getByRole('listitem', { current: 'step' }).textContent,
  ).toContain('Create vault')
  vault.isInitializing = false
  await fireEvent.click(view.getByTestId('setup-local-back'))
  expect(view.getByTestId('setup-local-review-title')).toBeTruthy()
  await fireEvent.click(view.getByTestId('setup-local-continue'))
  expect(document.activeElement).toBe(view.getByTestId('setup-resume-vault'))
  await fireEvent.click(view.getByTestId('setup-resume-vault'))
  expect(vault.firstRun).toBe(FirstRunStage.Vault)
  expect(onCreateDeviceVault).not.toHaveBeenCalled()
})

test('focuses the one unlock action without showing stored names or stale errors', async () => {
  const { view, vault } = renderReturningDevice([], WorkspaceSection.Setup)
  vault.errorMsg = 'Private message from the previous session'
  vault.deviceProtectionStatus = DeviceProtectionStatus.Passkey
  await tick()
  const unlock = view.getByTestId('setup-unlock-device')
  expect(view.queryByTestId('local-setup-progress')).toBeFalsy()
  await waitFor(() => expect(document.activeElement).toBe(unlock))
  expect(view.queryByTestId('identity-card')).toBeFalsy()
  expect(view.queryByText('Personal')).toBeFalsy()
  expect(view.queryByText(vault.errorMsg)).toBeFalsy()
  expect(view.queryByTestId('setup-resume-vault')).toBeFalsy()
})

test('holds a local setup private before its protection method is known and can retry a failed read', async () => {
  const { view, vault } = renderReturningDevice([], WorkspaceSection.Setup)
  vault.localVaultPresent = true
  vault.deviceProtectionStatus = DeviceProtectionStatus.Loading
  await tick()
  const screen = view.getByTestId('setup-locked-device')
  expect(view.queryByTestId('identity-card')).toBeFalsy()
  expect(screen.querySelector('[role="status"]')).toBeTruthy()
  expect(view.queryByTestId('setup-unlock-device')).toBeFalsy()
  expect(screen.querySelector('#setup-unlock-method')).toBeFalsy()
  vault.isInitializing = false
  vault.deviceProtectionStatus = DeviceProtectionStatus.Error
  const retry = vi.spyOn(vault, 'init').mockResolvedValue()
  await tick()
  expect(screen.querySelector('[role="alert"]')).toBeTruthy()
  const button = screen.querySelector('button')
  if (!button) throw new Error('Missing retry')
  await fireEvent.click(button)
  expect(retry).toHaveBeenCalledOnce()
})
