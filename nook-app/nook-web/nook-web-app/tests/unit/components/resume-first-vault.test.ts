import { fireEvent, render } from '@testing-library/svelte'
import { test, expect, vi } from 'vitest'
import {
  DeviceProtectionStatus,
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
import { FirstRunStage } from '$lib/vault/state/ui.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

function renderReturningDevice(vaults: IdentityVaultView[]) {
  const vault = VaultStateTestFixture.create()
  vi.spyOn(vault, 'showLoginVaultPicker', 'get').mockReturnValue(false)
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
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
  const { view } = renderReturningDevice([
    {
      storeId: 'store_existing',
      grantedToCurrentInstallation: true,
      membersMissingDek: [],
    },
  ])
  expect(view.queryByTestId('setup-resume-vault')).toBeFalsy()
  expect(view.getByTestId('identity-vault-row')).toBeTruthy()
})

test('a returning device can finish the vault it stopped short of creating', async () => {
  const { view, vault, onCreateDeviceVault } = renderReturningDevice([])
  expect(view.getByTestId('setup-manage-vaults')).toBeTruthy()
  await fireEvent.click(view.getByTestId('setup-resume-vault'))
  expect(vault.firstRun).toBe(FirstRunStage.Vault)
  expect(onCreateDeviceVault).not.toHaveBeenCalled()
})
