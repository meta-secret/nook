import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
import { ReceiverAccessSource } from '$lib/vault/state/session.svelte'
import { fireEvent, render, waitFor } from '@testing-library/svelte'
import { ok, err } from 'neverthrow'
import { expect, test, vi } from 'vitest'
import { DeviceProtectionStatus, NookLocalVaultUnlockState } from '$app-wasm'
import type { NookLocalVaultEntry } from '$app-wasm'
import ReceiverOfflineCopy from '$lib/components/join/ReceiverOfflineCopy.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import {
  IdentityControlViewKind,
  IdentityActionOutcome,
} from '$lib/vault/identity-control.svelte'
import {
  VaultStorageFailure,
  VaultStorageFailureKind,
} from '$lib/runtime/storage-failure'
import { ProviderSetupKinds } from '$lib/vault/provider-setup-kinds'
import en from '../../../../../nook-platform/nook-app-common/locales/en.json' with { type: 'json' }

function entry(storeId: string): NookLocalVaultEntry {
  return {
    storeId,
    label: 'Work',
    lastUnlockedAt: '',
    unlockState: NookLocalVaultUnlockState.Unlocked,
    display_label: () => 'Work',
    free: vi.fn(),
    [Symbol.dispose]: vi.fn(),
  }
}

function admitted(
  stores: string[] = ['work'],
  held: NookLocalVaultEntry[] = [],
  source = ReceiverAccessSource.Invitation,
) {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(en)
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  vault.localVaults = held
  const received = {
    source,
    identityId: 'personal',
    cloud: ProviderSetupKinds.S3,
  }
  vault.receivedVaultAccess = received
  vault.identityControl.view = {
    kind: IdentityControlViewKind.Ready,
    snapshot: {
      identityId: received.identityId,
      identityLabel: 'Personal',
      standing: 'member',
      members: [
        {
          appId: 'receiver',
          label: 'Phone',
          isCurrentInstallation: true,
          onCurrentDevice: true,
          approvedBy: { kind: 'invite' },
        },
      ],
      devices: [],
      deviceCount: 2,
      extensionOnThisDevice: 'notJoined',
      joinRequests: [],
      mounts: [],
      recoveryPassphrases: [],
      vaults: [
        ...stores.map((storeId) => ({
          storeId,
          grantedToCurrentInstallation: true,
          membersMissingDek: [],
        })),
        {
          storeId: 'withheld',
          grantedToCurrentInstallation: false,
          membersMissingDek: [],
        },
      ],
    },
  }
  vi.spyOn(vault.identityControl, 'readAwayVaultNames').mockResolvedValue()
  const open = vi
    .spyOn(vault.identityControl, 'openVault')
    .mockResolvedValue(ok(IdentityActionOutcome.Completed))
  const view = render(ReceiverOfflineCopy, { vault, received })
  return { view, vault, open }
}

test('saves only the explicitly chosen granted vault and requires the local catalog before completing', async () => {
  const { view, vault, open } = admitted(['first', 'second'])
  expect(view.getByText(en.receiver.invite_sender)).toBeTruthy()
  expect(open).not.toHaveBeenCalled()
  expect(view.queryByRole('radio', { name: 'withheld' })).toBeFalsy()
  await fireEvent.click(view.getByRole('radio', { name: 'second' }))
  const save = view.getByTestId('receiver-save-offline')
  await fireEvent.click(save)
  expect(open).toHaveBeenCalledWith('second')
  expect(view.getByRole('alert').textContent).toContain(en.receiver.save_failed)
  expect(view.queryByTestId('receiver-open-vault')).toBeFalsy()
  open.mockImplementationOnce(async (id) => {
    vault.localVaults = [entry(id)]
    return ok(IdentityActionOutcome.Completed)
  })
  await fireEvent.click(save)
  await waitFor(() =>
    expect(view.getByTestId('receiver-open-vault')).toBeTruthy(),
  )
  expect(document.activeElement).toBe(view.getByTestId('receiver-open-vault'))
  expect(view.getByTestId('receiver-device-count').textContent).toContain('2')
  expect(view.getByText(/Phone ·/)).toBeTruthy()
  await fireEvent.click(view.getByRole('radio', { name: 'first' }))
  open.mockImplementationOnce(async (id) => {
    vault.localVaults = [...vault.localVaults, entry(id)]
    return ok(IdentityActionOutcome.Completed)
  })
  await fireEvent.click(view.getByTestId('receiver-save-offline'))
  await fireEvent.click(
    view.getByRole('radio', { name: 'Work', checked: false }),
  )
  expect(view.getByTestId('receiver-open-vault')).toBeTruthy()
  expect(view.queryByTestId('receiver-save-offline')).toBeFalsy()
})

test('an unsuccessful save keeps the explicit retry action, and an already-held copy needs no second save', async () => {
  const { view, open } = admitted()
  open.mockResolvedValueOnce(
    err(new VaultStorageFailure(VaultStorageFailureKind.OperationFailed)),
  )
  await fireEvent.click(view.getByTestId('receiver-save-offline'))
  expect(view.getByRole('alert')).toBeTruthy()
  expect(view.queryByTestId('receiver-open-vault')).toBeFalsy()
  view.unmount()
  const held = admitted(['work'], [entry('work')])
  expect(held.view.getByTestId('receiver-open-vault')).toBeTruthy()
  expect(held.open).not.toHaveBeenCalled()
})

test('zero grants never offer a local save', () => {
  const { view, open } = admitted([])
  expect(view.getByRole('status').textContent).toContain(en.receiver.no_vaults)
  expect(
    view.getByTestId('receiver-steps').querySelector('[aria-current=step]')
      ?.textContent,
  ).toContain(en.receiver.connect_device)
  expect(view.queryByTestId('receiver-save-offline')).toBeFalsy()
  expect(open).not.toHaveBeenCalled()
})

test('keeps a recovered backup neutral and advances only for an actionable granted vault', () => {
  const { view } = admitted(['work'], [], ReceiverAccessSource.Backup)
  expect(view.getByText(en.receiver.other_device)).toBeTruthy()
  expect(view.queryByText(en.receiver.invite_sender)).toBeFalsy()
  expect(
    view.getByTestId('receiver-steps').querySelector('[aria-current=step]')
      ?.textContent,
  ).toContain(en.receiver.save_offline)
  expect(
    view.getByTestId('receiver-save-offline').hasAttribute('disabled'),
  ).toBe(false)
})

test.each([
  { stores: [], held: [] },
  { stores: ['work'], held: [] },
  { stores: ['work'], held: [entry('work')] },
])(
  'admitted receiver Back preserves membership and available local copies',
  async ({ stores, held }) => {
    const { view, vault, open } = admitted(stores, held)
    const navigate = vi.spyOn(vault, 'openSection')
    const identity = vault.identityControl.snapshot
    await fireEvent.click(view.getByTestId('receiver-back-vaults'))
    expect(navigate).toHaveBeenCalledExactlyOnceWith(
      WorkspaceSection.Identities,
    )
    expect(vault.receivedVaultAccess).toBe(false)
    expect(vault.localVaults.map((row) => row.storeId)).toEqual(
      held.map((row) => row.storeId),
    )
    expect(vault.identityControl.snapshot).toBe(identity)
    expect(open).not.toHaveBeenCalled()
  },
)

test('keeps an already-held copy in Step 04 until the signed invitation finishes', async () => {
  const { view, vault, open } = admitted(['work'], [entry('work')])
  vault.isInviteBusy = true
  await waitFor(() =>
    expect(
      view.getByTestId('receiver-connection-status').textContent,
    ).toContain(en.receiver.connecting),
  )
  expect(
    view.getByRole('heading', { name: en.receiver.connect_device }),
  ).toBeTruthy()
  expect(view.queryByTestId('receiver-device-count')).toBeFalsy()
  expect(view.queryByTestId('receiver-open-vault')).toBeFalsy()
  vault.isInviteBusy = false
  await waitFor(() =>
    expect(view.getByTestId('receiver-open-vault')).toBeTruthy(),
  )
  expect(view.queryByTestId('receiver-connection-status')).toBeFalsy()
  expect(open).not.toHaveBeenCalled()
})
