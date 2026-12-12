import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
import { ReceiverAccessSource } from '$lib/vault/state/session.svelte'
import { fireEvent, render, waitFor, within } from '@testing-library/svelte'
import { ok, err } from 'neverthrow'
import { Deferred, Effect } from 'effect'
import { tick } from 'svelte'
import { expect, test, vi } from 'vitest'
import {
  DeviceProtectionStatus,
  NookLocalVaultUnlockState,
  NookVaultManager,
} from '$app-wasm'
import type { NookLocalVaultEntry } from '$app-wasm'
import ReceiverOfflineCopy from '$lib/components/join/ReceiverOfflineCopy.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import {
  IdentityControlViewKind,
  IdentityActionOutcome,
} from '$lib/vault/identity-control.svelte'
import { NativeVaultStorageFailure } from '$lib/runtime/storage-failure'
import { ProviderSetupKinds } from '$lib/vault/provider-setup-kinds'
import { en } from '../../fixtures/locales'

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
      creation: { state: 'Unavailable' },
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

test('clicking a vault label changes the one selected grant without opening it', async () => {
  const stores: string[] = ['first', 'second']
  const { view, open } = admitted(stores)
  const choices = within(view.getByTestId('receiver-vault-choice'))
  const first = choices.getByLabelText('first')
  const second = choices.getByLabelText('second')

  await fireEvent.click(choices.getByText('first'))
  expect(first.matches(':checked')).toBe(true)
  await fireEvent.click(choices.getByText('second'))
  expect(first.matches(':checked')).toBe(false)
  expect(second.matches(':checked')).toBe(true)
  expect(open).not.toHaveBeenCalled()
})

test('saves only the explicitly chosen granted vault and requires the local catalog before completing', async () => {
  const { view, vault, open } = admitted(['first', 'second'])
  expect(view.getByRole('figure', { name: en.receiver.diagram })).toBeTruthy()
  expect(open).not.toHaveBeenCalled()
  expect(view.queryByRole('radio', { name: 'withheld' })).toBeFalsy()
  await fireEvent.click(view.getByRole('radio', { name: 'second' }))
  await fireEvent.click(view.getByTestId('receiver-save-offline'))
  await waitFor(() => expect(open).toHaveBeenCalledWith('second'))
  expect((await view.findByRole('alert')).textContent).toContain(
    en.receiver.save_failed,
  )
  expect(view.queryByTestId('receiver-open-vault')).toBeFalsy()
  open.mockImplementationOnce(async (id) => {
    vault.localVaults = [entry(id)]
    return ok(IdentityActionOutcome.Completed)
  })
  await fireEvent.click(view.getByTestId('receiver-save-offline'))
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
    await view.findByRole('radio', { name: 'Work', checked: false }),
  )
  expect(view.getByTestId('receiver-open-vault')).toBeTruthy()
  expect(view.queryByTestId('receiver-save-offline')).toBeFalsy()
})

test('an unsuccessful save keeps the explicit retry action, and an already-held copy needs no second save', async () => {
  const { view, open } = admitted()
  open.mockResolvedValueOnce(
    err(new NativeVaultStorageFailure(new Error('provider unavailable'))),
  )
  await fireEvent.click(view.getByTestId('receiver-save-offline'))
  expect(await view.findByRole('alert')).toBeTruthy()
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
  expect(
    view.getByRole('figure', { name: en.receiver.neutral_diagram }),
  ).toBeTruthy()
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
    view.getByRole('heading', { name: en.receiver.connect_device, level: 2 }),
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

test('shows both stages of a named sync throughout a signed roster refresh, and waits for durable completion', async () => {
  const { vault, view, open } = admitted(['first', 'second'])
  const initialView = vault.identityControl.view
  const renameHold = Effect.runSync(Deferred.make<void>())
  const syncHold = Effect.runSync(Deferred.make<void>())
  const rename = vi
    .spyOn(vault.identityControl, 'rename')
    .mockImplementation(async () => {
      await Effect.runPromise(Deferred.await(renameHold))
      return ok(IdentityActionOutcome.Completed)
    })
  open.mockImplementation(async (storeId) => {
    vault.localVaults = [entry(storeId)]
    await Effect.runPromise(Deferred.await(syncHold))
    vault.openActiveVault(storeId)
    vault.isAuthenticated = true
    vault.sessionEpoch += 1
    return ok(IdentityActionOutcome.Completed)
  })
  await fireEvent.click(view.getByRole('radio', { name: 'second' }))
  await fireEvent.input(view.getByTestId('receiver-device-name'), {
    target: { value: 'Kitchen Mac' },
  })
  const submit = view.getByTestId('receiver-save-offline')
  expect(submit.textContent).toContain(en.receiver.sync_here)
  submit.click()
  submit.click()
  await waitFor(() =>
    expect(view.getByTestId('receiver-sync-status').textContent).toContain(
      en.receiver.saving_name,
    ),
  )
  await waitFor(() => expect(rename).toHaveBeenCalledTimes(1))
  expect(open).not.toHaveBeenCalled()
  vault.identityControl.view = { kind: IdentityControlViewKind.Loading }
  await tick()
  expect(
    view.getByTestId('receiver-steps').querySelector('[aria-current=step]')
      ?.textContent,
  ).toContain(en.receiver.save_offline)
  expect(view.getByText('Kitchen Mac')).toBeTruthy()
  Effect.runSync(Deferred.succeed(renameHold, void 0))
  await waitFor(() =>
    expect(view.getByTestId('receiver-sync-status').textContent).toContain(
      en.receiver.syncing,
    ),
  )
  await waitFor(() => expect(open).toHaveBeenCalledExactlyOnceWith('second'))
  vault.identityControl.view = initialView
  await tick()
  expect(view.queryByTestId('receiver-open-vault')).toBeFalsy()
  expect(view.getByTestId('receiver-back-vaults').matches(':disabled')).toBe(
    true,
  )
  Effect.runSync(Deferred.succeed(syncHold, void 0))
  expect(await view.findByTestId('receiver-open-vault')).toBeTruthy()
  expect(view.getByRole('heading', { name: en.receiver.saved })).toBeTruthy()
  expect(vault.receivedVaultAccess).toBeTruthy()
})

test.each(['rename', 'sync'])(
  'a rejected %s keeps the edited name and the exact vault for retry',
  async (phase) => {
    const { vault, view, open } = admitted(['first', 'second'])
    const rename = vi
      .spyOn(vault.identityControl, 'rename')
      .mockResolvedValue(ok(IdentityActionOutcome.Completed))
    if (phase === 'rename')
      rename.mockRejectedValueOnce(new Error('interrupted'))
    else open.mockRejectedValueOnce(new Error('interrupted'))
    await fireEvent.click(view.getByRole('radio', { name: 'second' }))
    await fireEvent.input(view.getByTestId('receiver-device-name'), {
      target: { value: 'Kitchen Mac' },
    })
    await fireEvent.click(view.getByTestId('receiver-save-offline'))
    expect((await view.findByRole('alert')).textContent).toContain(
      en.receiver.save_failed,
    )
    expect(view.getByDisplayValue('Kitchen Mac')).toBeTruthy()
    expect(
      view.getByRole('radio', { name: 'second', checked: true }),
    ).toBeTruthy()
    expect(view.queryByTestId('receiver-open-vault')).toBeFalsy()
    open.mockImplementationOnce(async (id) => {
      vault.localVaults = [entry(id)]
      return ok(IdentityActionOutcome.Completed)
    })
    await fireEvent.click(view.getByTestId('receiver-save-offline'))
    expect(await view.findByTestId('receiver-open-vault')).toBeTruthy()
    expect(open).toHaveBeenLastCalledWith('second')
  },
)

test('a replaced receipt cannot start the download after an earlier name operation completes', async () => {
  const { vault, view, open } = admitted()
  const paused = Effect.runSync(Deferred.make<void>())
  const rename = vi
    .spyOn(vault.identityControl, 'rename')
    .mockImplementation(async () => {
      await Effect.runPromise(Deferred.await(paused))
      return ok(IdentityActionOutcome.Completed)
    })
  await fireEvent.input(view.getByTestId('receiver-device-name'), {
    target: { value: 'Kitchen Mac' },
  })
  await fireEvent.click(view.getByTestId('receiver-save-offline'))
  await waitFor(() => expect(rename).toHaveBeenCalledOnce())
  vault.receivedVaultAccess = false
  Effect.runSync(Deferred.succeed(paused, void 0))
  await waitFor(() =>
    expect(view.queryByTestId('receiver-sync-status')).toBeFalsy(),
  )
  expect(open).not.toHaveBeenCalled()
})

test('opening an already-held vault handles rejection and navigates only after the exact vault is open', async () => {
  const { vault, view } = admitted(['work'], [entry('work')])
  const navigate = vi.spyOn(vault, 'openSection')
  const selected = vi
    .spyOn(vault, 'chooseLoginVault')
    .mockRejectedValueOnce(new Error('temporary'))
    .mockResolvedValue(true)
  const load = vi.spyOn(vault, 'loadDb').mockImplementation(async () => {
    vault.isAuthenticated = true
    vault.openActiveVault('work')
    vault.sessionEpoch += 1
  })
  vi.spyOn(vault, 'useThisBrowser').mockImplementation(() => {})
  await fireEvent.click(view.getByTestId('receiver-open-vault'))
  expect((await view.findByRole('alert')).textContent).toContain(
    en.receiver.open_failed,
  )
  expect(vault.receivedVaultAccess).toBeTruthy()
  expect(navigate).not.toHaveBeenCalled()
  await fireEvent.click(view.getByTestId('receiver-open-vault'))
  await waitFor(() =>
    expect(navigate).toHaveBeenCalledExactlyOnceWith(WorkspaceSection.Vault),
  )
  expect(selected).toHaveBeenLastCalledWith('work')
  expect(load).toHaveBeenCalledOnce()
  expect(vault.receivedVaultAccess).toBe(false)
})

test('a revoked vault is never implicitly replaced by the sole remaining grant', async () => {
  const { vault, view, open } = admitted(['first', 'second'])
  await fireEvent.click(view.getByRole('radio', { name: 'second' }))
  const snapshot = vault.identityControl.snapshot
  if (!snapshot) throw new Error('Expected admitted identity')
  vault.identityControl.view = {
    kind: IdentityControlViewKind.Ready,
    snapshot: {
      ...snapshot,
      vaults: snapshot.vaults.filter((row) => row.storeId !== 'second'),
    },
  }
  await tick()
  expect(view.queryByTestId('receiver-save-offline')).toBeFalsy()
  await fireEvent.click(view.getByRole('radio', { name: 'first' }))
  expect(view.getByTestId('receiver-save-offline')).toBeTruthy()
  expect(open).not.toHaveBeenCalled()
})

test('a refused navigation keeps the ready vault and focus for retry', async () => {
  const { vault, view, open } = admitted(['work'], [entry('work')])
  vault.isAuthenticated = true
  vault.openActiveVault('work')
  const receipt = vault.receivedVaultAccess
  const navigate = vi.spyOn(vault, 'openSection').mockImplementationOnce(() => {
    vault.errorMsg = 'Navigation failed'
  })
  await fireEvent.click(view.getByTestId('receiver-open-vault'))
  expect((await view.findByRole('alert')).textContent).toContain(
    'Navigation failed',
  )
  expect(vault.receivedVaultAccess).toBe(receipt)
  await waitFor(() =>
    expect(document.activeElement).toBe(
      view.getByTestId('receiver-open-vault'),
    ),
  )
  await fireEvent.click(view.getByTestId('receiver-open-vault'))
  await waitFor(() => expect(vault.receivedVaultAccess).toBe(false))
  expect(navigate).toHaveBeenCalledTimes(2)
  expect(open).not.toHaveBeenCalled()
})

test('a retry after failed name publication reuses the locally signed name on the admitted identity', async () => {
  const { vault } = admitted()
  const receiver = vault.receivedVaultAccess
  const snapshot = vault.identityControl.snapshot
  if (!receiver || !snapshot) throw new Error('Expected signed receiver')
  const manager = new NookVaultManager()
  try {
    VaultStateTestFixture.runStorageImmediately(vault)
    vi.spyOn(vault, 'admitManager').mockReturnValue(ok(manager))
    let durableName = 'Phone'
    vi.spyOn(manager, 'identity_control_snapshot').mockImplementation(
      async () => ({
        ...snapshot,
        members: snapshot.members.map((member) => ({
          ...member,
          label: durableName,
        })),
      }),
    )
    const appended = vi
      .spyOn(manager, 'rename_identity_member')
      .mockImplementation(async (...[, name]) => {
        durableName = name
      })
    const publish = vi
      .spyOn(vault.identityControl, 'syncWithMounts')
      .mockResolvedValueOnce(
        err(new NativeVaultStorageFailure(new Error('provider unavailable'))),
      )
      .mockResolvedValue(ok(IdentityActionOutcome.Completed))
    const request: Parameters<typeof vault.identityControl.rename>[0] = {
      appId: 'receiver',
      label: 'Kitchen Mac',
      receiver,
    }
    expect((await vault.identityControl.rename(request)).isErr()).toBe(true)
    expect((await vault.identityControl.rename(request)).isOk()).toBe(true)
    expect(appended).toHaveBeenCalledExactlyOnceWith('receiver', 'Kitchen Mac')
    expect(publish).toHaveBeenCalledTimes(2)
    expect(publish).toHaveBeenLastCalledWith(receiver.identityId)
  } finally {
    manager.free()
  }
})
