import { afterEach, beforeAll, describe, expect, test, vi } from 'vitest'
import { err, ok } from 'neverthrow'
import initNookWasm, {
  DeviceProtectionStatus,
  NookVaultManager,
  NookEnrollmentIssueInput,
  NookEnrollmentProvider,
  type KeyringControlSnapshot,
} from '$app-wasm'
import {
  NativeVaultStorageFailure,
  VaultStorageFailure,
  VaultStorageFailureKind,
} from '$lib/runtime/storage-failure'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import {
  KeyringActionOutcome,
  KeyringControlViewKind,
} from '$lib/vault/keyring-control.svelte'
import { publishDriveInvite } from '$lib/vault/publish-drive-invite'
import { KeyringPages } from '$lib/vault/keyring-pages'
import { ProviderSetupKinds } from '$lib/vault/provider-setup-kinds'
import { ProviderSaveOutcome } from '$lib/vault/providers.svelte'
import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
import type { VaultState } from '$lib/vault.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { ProviderRowFixture } from '../provider-fixtures'

beforeAll(async () => {
  await initNookWasm()
})

afterEach(() => vi.restoreAllMocks())

/** A keyring unlocked on this browser with none of its vaults open. */
function unlocked(): VaultState {
  const vault = VaultStateTestFixture.create()
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  return vault
}

describe('KeyringPages', () => {
  test('a page opens in place of the hub only for the unlocked keyring without an open vault', () => {
    const vault = unlocked()
    const pages = new KeyringPages(vault)
    expect(pages.pageShown).toBe(false)
    expect(vault.keyringInUse).toBe(false)

    pages.show(WorkspaceSection.Overview)
    expect(pages.pageShown).toBe(false)
    expect(vault.keyringInUse).toBe(true)

    pages.show(WorkspaceSection.Devices)
    expect(pages.pageShown).toBe(true)

    // Locked again: its passkey has to open it.
    vault.deviceProtectionStatus = DeviceProtectionStatus.Passkey
    expect(pages.pageShown).toBe(false)
    expect(vault.keyringInUse).toBe(false)

    vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    vault.isAuthenticated = true
    expect(pages.pageShown).toBe(false)
    expect(vault.keyringInUse).toBe(true)
  })

  test('Vaults and Import have no page without a vault', () => {
    const vault = unlocked()
    const pages = new KeyringPages(vault)
    for (const section of [WorkspaceSection.Vaults, WorkspaceSection.Import]) {
      pages.show(section)
      expect(pages.pageShown).toBe(false)
    }
  })

  test('Sync chosen from the card opens with a provider being added', () => {
    const vault = unlocked()
    const begin = vi.spyOn(vault, 'beginAddProvider')
    const pages = new KeyringPages(vault)

    pages.manage(WorkspaceSection.Sync)
    expect(begin).toHaveBeenCalledOnce()
    expect(vault.keyringPage).toBe(WorkspaceSection.Sync)

    pages.manage(WorkspaceSection.AddDevice)
    expect(begin).toHaveBeenCalledOnce()
    expect(vault.keyringPage).toBe(WorkspaceSection.AddDevice)
  })

  test.each([WorkspaceSection.Keyrings, WorkspaceSection.Overview])(
    'leaving an invitation restores %s without opening a vault',
    (origin) => {
      const vault = unlocked()
      const pages = new KeyringPages(vault)
      pages.show(origin)
      pages.manage(WorkspaceSection.AddDevice)
      new KeyringPages(vault).back()
      expect(vault.keyringPage).toBe(origin)
      expect(vault.isAuthenticated).toBe(false)
    },
  )

  test('Back returns to the overview and drops a provider being added', () => {
    const vault = unlocked()
    const cancelSetup = vi.spyOn(vault, 'cancelProviderSetup')
    const cancelAdd = vi.spyOn(vault, 'cancelAddProvider')
    const pages = new KeyringPages(vault)

    pages.show(WorkspaceSection.Keys)
    pages.back()
    expect(vault.keyringPage).toBe(WorkspaceSection.Overview)
    expect(cancelSetup).not.toHaveBeenCalled()

    vault.activateLoginSetup(ProviderSetupKinds.GOOGLE_DRIVE)
    pages.show(WorkspaceSection.Sync)
    pages.back()
    expect(vault.keyringPage).toBe(WorkspaceSection.Overview)
    expect(cancelSetup).toHaveBeenCalledOnce()
    expect(cancelAdd).toHaveBeenCalledOnce()
  })

  test('a keyring added beside the one in use keeps the sign-in and ends on the hub', async () => {
    const vault = unlocked()
    const savedForAdded = vi
      .spyOn(vault, 'saveProviderForAddedKeyring')
      .mockResolvedValue(ok(ProviderSaveOutcome.Saved))
    const save = vi.spyOn(vault, 'ensureProviderSaved')
    const sync = vi.spyOn(vault.keyringControl, 'syncWithMounts')
    const cancelSetup = vi.spyOn(vault, 'cancelProviderSetup')
    const cancelAdd = vi.spyOn(vault, 'cancelAddProvider')
    vault.activateLoginSetup(ProviderSetupKinds.GOOGLE_DRIVE)
    const pages = new KeyringPages(vault)
    pages.addSyncProvider()

    await pages.keyringAddedBeside({
      keyringId: 'idn_inspirealien',
      label: 'inspire-alien-floor',
    })

    // The sign-in serves the added keyring; the one in use gets nothing.
    expect(savedForAdded).toHaveBeenCalledWith('idn_inspirealien')
    expect(save).not.toHaveBeenCalled()
    expect(sync).not.toHaveBeenCalled()
    expect(cancelSetup).toHaveBeenCalledOnce()
    expect(cancelAdd).toHaveBeenCalledOnce()
    // No Sync page in between: the hub shows the added keyring.
    expect(vault.keyringPage).toBe(WorkspaceSection.Keyrings)
    const added: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.ProviderIdentitiesAddedHere,
      replacements: { identity: 'inspire-alien-floor' },
    }
    expect(vault.successMsg).toBe(vault.t(added))
  })

  test('a keyring added beside whose provider cannot be saved says why on the hub', async () => {
    const vault = unlocked()
    const refused = new VaultStorageFailure(
      VaultStorageFailureKind.DuplicateProvider,
    )
    vi.spyOn(vault, 'saveProviderForAddedKeyring').mockResolvedValue(
      err(refused),
    )
    vault.activateLoginSetup(ProviderSetupKinds.GOOGLE_DRIVE)

    await new KeyringPages(vault).keyringAddedBeside({
      keyringId: 'idn_inspirealien',
      label: 'inspire-alien-floor',
    })

    expect(vault.keyringPage).toBe(WorkspaceSection.Keyrings)
    expect(vault.errorMsg).toBe(vault.t(refused.translationKey))
    expect(vault.successMsg).toBe('')
  })

  test('connecting saves the provider being set up, gives the keyring its log, then copies it', async () => {
    const vault = unlocked()
    const order: string[] = []
    vi.spyOn(vault, 'ensureProviderSaved').mockImplementation(() => {
      order.push('save')
      return Promise.resolve(ok(ProviderSaveOutcome.Saved))
    })
    vi.spyOn(vault.keyringControl, 'refresh').mockImplementation(() => {
      order.push('log')
      return Promise.resolve(ok(KeyringActionOutcome.Completed))
    })
    vi.spyOn(vault.keyringControl, 'syncWithMounts').mockImplementation(() => {
      order.push('sync')
      return Promise.resolve(ok(KeyringActionOutcome.Completed))
    })
    vault.activateLoginSetup(ProviderSetupKinds.GOOGLE_DRIVE)

    await new KeyringPages(vault).connectProvider()

    expect(order).toEqual(['save', 'log', 'sync'])
    expect(vault.errorMsg).toBe('')
    // Setup ends on the keyring's card, saying what changed.
    expect(vault.keyringPage).toBe(WorkspaceSection.Keyrings)
    const done: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.ProviderIdentitiesSetUpHere,
      replacements: { identity: vault.t(I18N_KEYS.WorkspaceIdentityFallback) },
    }
    expect(vault.successMsg).toBe(vault.t(done))
  })

  test('a keyring just brought here opens the panel of a vault it holds elsewhere', async () => {
    const vault = unlocked()
    const snapshot: KeyringControlSnapshot = {
      keyringId: 'idn_personalide',
      keyringLabel: 'Personal',
      standing: 'member',
      members: [],
      devices: [],
      deviceCount: 0,
      creation: { state: 'Unavailable' },
      extensionOnThisDevice: 'notJoined',
      joinRequests: [],
      vaults: [
        {
          storeId: 'store_awayvault1',
          grantedToCurrentInstallation: true,
          membersMissingDek: [],
        },
      ],
      mounts: [],
      recoveryPassphrases: [],
    }
    vi.spyOn(vault, 'ensureProviderSaved').mockResolvedValue(
      ok(ProviderSaveOutcome.Saved),
    )
    vi.spyOn(vault.keyringControl, 'refresh').mockImplementation(() => {
      vault.keyringControl.view = {
        kind: KeyringControlViewKind.Ready,
        snapshot,
      }
      return Promise.resolve(ok(KeyringActionOutcome.Completed))
    })
    vi.spyOn(vault.keyringControl, 'syncWithMounts').mockResolvedValue(
      ok(KeyringActionOutcome.Completed),
    )
    vault.activateLoginSetup(ProviderSetupKinds.GOOGLE_DRIVE)

    await new KeyringPages(vault).connectProvider()

    expect(vault.keyringPage).toBe(WorkspaceSection.Keyrings)
    expect(vault.vaultPanelStoreId).toBe('store_awayvault1')
  })

  test('with nothing being set up, connecting only copies the keyring log', async () => {
    const vault = unlocked()
    const save = vi.spyOn(vault, 'ensureProviderSaved')
    vi.spyOn(vault.keyringControl, 'refresh').mockResolvedValue(
      ok(KeyringActionOutcome.Completed),
    )
    const sync = vi
      .spyOn(vault.keyringControl, 'syncWithMounts')
      .mockResolvedValue(ok(KeyringActionOutcome.Completed))

    const pages = new KeyringPages(vault)
    pages.show(WorkspaceSection.Sync)
    await pages.connectProvider()

    expect(save).not.toHaveBeenCalled()
    expect(sync).toHaveBeenCalledOnce()
    expect(vault.keyringPage).toBe(WorkspaceSection.Sync)
    expect(vault.successMsg).toBe('')
  })

  test('a provider that cannot be saved stops before any copy and says why', async () => {
    const vault = unlocked()
    const failure = new VaultStorageFailure(
      VaultStorageFailureKind.DuplicateProvider,
    )
    vi.spyOn(vault, 'ensureProviderSaved').mockResolvedValue(err(failure))
    const sync = vi.spyOn(vault.keyringControl, 'syncWithMounts')
    vault.activateLoginSetup(ProviderSetupKinds.GOOGLE_DRIVE)

    await new KeyringPages(vault).connectProvider()

    expect(sync).not.toHaveBeenCalled()
    expect(vault.errorMsg).toBe(vault.t(failure.translationKey))
  })

  test('a failed copy of the keyring log says why', async () => {
    const vault = unlocked()
    const failure = new NativeVaultStorageFailure(
      new Error('provider unavailable'),
    )
    vi.spyOn(vault.keyringControl, 'syncWithMounts').mockResolvedValue(
      err(failure),
    )

    await new KeyringPages(vault).syncLog()

    expect(vault.errorMsg).toBe(vault.t(failure.translationKey))
  })
})

describe('looking at a keyring with no vault open', () => {
  test('reads the log it has and creates none', async () => {
    const vault = unlocked()
    const created = vi.spyOn(vault.keyringControl, 'refresh')
    const read = vi
      .spyOn(vault.keyringControl, 'loadSnapshot')
      .mockResolvedValue(ok(KeyringActionOutcome.Completed))

    await vault.keyringControl.followOpenVault()
    await vault.keyringControl.showPage()

    expect(read).toHaveBeenCalledTimes(2)
    expect(created).not.toHaveBeenCalled()
  })
})

describe('naming this browser in its keyring', () => {
  function keyring(label: string): KeyringControlSnapshot {
    return {
      keyringId: 'idn_home',
      keyringLabel: 'Home',
      standing: 'member',
      members: [
        {
          appId: 'app_here',
          label,
          isCurrentInstallation: true,
          onCurrentDevice: true,
          approvedBy: { kind: 'founder' },
        },
      ],
      devices: [],
      deviceCount: 1,
      creation: { state: 'Unavailable' },
      extensionOnThisDevice: 'notJoined',
      joinRequests: [],
      vaults: [],
      mounts: [],
      recoveryPassphrases: [],
    }
  }

  function openKeyring(label: string) {
    const vault = unlocked()
    vault.isAuthenticated = true
    const manager = new NookVaultManager()
    VaultStateTestFixture.runStorageImmediately(vault)
    vi.spyOn(vault, 'admitManager').mockReturnValue(ok(manager))
    vi.spyOn(manager, 'keyring_control_snapshot').mockResolvedValue(
      keyring(label),
    )
    const rename = vi
      .spyOn(manager, 'rename_keyring_member')
      .mockResolvedValue()
    const completed = ok(KeyringActionOutcome.Completed)
    vi.spyOn(vault.keyringControl, 'refresh').mockResolvedValue(completed)
    const sync = vi
      .spyOn(vault.keyringControl, 'syncWithMounts')
      .mockResolvedValue(completed)
    vi.spyOn(vault.keyringControl, 'reconcileOpenVault').mockResolvedValue(
      completed,
    )
    return { vault, manager, rename, sync }
  }

  test('sync never publishes an unnamed browser’s local device description', async () => {
    const { vault, rename, sync } = openKeyring('')

    await vault.keyringControl.followOpenVault()

    expect(rename).not.toHaveBeenCalled()
    expect(sync).toHaveBeenCalledOnce()
  })

  test.each(['sync failure', 'changed scope'])(
    'Drive leaves the previous invitation untouched after %s',
    async (failure) => {
      const publish =
        vi.fn<Parameters<typeof publishDriveInvite>[0]['prepared']['publish']>()
      const free = vi.fn()
      const syncError = new VaultStorageFailure(
        VaultStorageFailureKind.TimedOut,
      )
      let current = true
      const request: Parameters<typeof publishDriveInvite>[0] = {
        prepared: { publish, free },
        sync: async () => {
          if (failure === 'sync failure') return err(syncError)
          current = false
          return ok(KeyringActionOutcome.Completed)
        },
        current: () => current,
      }
      const result = await publishDriveInvite(request)
      expect(result.isErr()).toBe(true)
      if (result.isErr()) {
        expect(result.error.kind).toBe(
          failure === 'sync failure'
            ? VaultStorageFailureKind.TimedOut
            : VaultStorageFailureKind.GenerationChanged,
        )
      }
      expect(publish).not.toHaveBeenCalled()
      expect(free).toHaveBeenCalledOnce()
    },
  )

  test('issuing an invitation leaves an unnamed browser unnamed', async () => {
    const { vault, manager, rename, sync } = openKeyring('')
    const issue = vi
      .spyOn(manager, 'issue_keyring_invite_code')
      .mockResolvedValue('invite')
    const input = NookEnrollmentIssueInput.for_keyring(
      [NookEnrollmentProvider.local()],
      'idn_home',
      'Home',
      'entry',
      '2026-01-02T03:04:05Z',
    )
    try {
      const request: Parameters<typeof vault.keyringControl.issueInvite>[0] = {
        input,
        passphrase: 'invitation',
      }
      expect((await vault.keyringControl.issueInvite(request)).isOk()).toBe(
        true,
      )
      expect(issue).toHaveBeenCalledOnce()
      expect(rename).not.toHaveBeenCalled()
      expect(sync).toHaveBeenCalledOnce()
    } finally {
      input.free()
    }
  })

  test('a delayed overview read cannot restore member details after a reset', async () => {
    const { vault, manager } = openKeyring('Office laptop')
    vi.spyOn(manager, 'keyring_replication_providers').mockImplementation(
      async (providers) => providers,
    )
    const pending = vault.keyringControl.loadSnapshot()
    vault.clearUnlockedSession(false)
    expect((await pending).isErr()).toBe(true)
    expect(vault.keyringControl.snapshot).toBe(false)
  })

  test('a browser with a name keeps it', async () => {
    const { vault, rename } = openKeyring('Work laptop')

    await vault.keyringControl.followOpenVault()

    expect(rename).not.toHaveBeenCalled()
  })
})

describe('adding a sync provider from the keyring overview', () => {
  function overviewVault(): VaultState {
    const vault = VaultStateTestFixture.create()
    vault.providers = []
    vault.keyringPage = WorkspaceSection.Overview
    return vault
  }

  test('returns to the overview once the provider is added', () => {
    const vault = overviewVault()
    const pages = new KeyringPages(vault)

    pages.addSyncProvider()
    expect(vault.keyringPage).toBe(WorkspaceSection.Sync)
    expect(vault.addProviderOpen).toBe(true)

    // Still choosing: the Sync page stays.
    pages.followProviderAdd()
    expect(vault.keyringPage).toBe(WorkspaceSection.Sync)

    vault.providers = [
      ProviderRowFixture.github(ProviderRowFixture.unscoped('github-1')),
    ]
    vault.addProviderOpen = false
    pages.followProviderAdd()
    expect(vault.keyringPage).toBe(WorkspaceSection.Overview)
  })

  test('a flow closed without a provider stays on Sync', () => {
    const vault = overviewVault()
    const pages = new KeyringPages(vault)

    pages.addSyncProvider()
    vault.cancelAddProvider()
    pages.followProviderAdd()
    expect(vault.keyringPage).toBe(WorkspaceSection.Sync)

    // A later provider added from Sync itself does not leave it.
    vault.providers = [
      ProviderRowFixture.github(ProviderRowFixture.unscoped('github-1')),
    ]
    pages.followProviderAdd()
    expect(vault.keyringPage).toBe(WorkspaceSection.Sync)
  })
})

describe('choosing a vault before routing from the keyring checklist', () => {
  test.each(['failed', 'stale', 'other', 'missing', 'selected'])(
    'the vault selection is %s',
    async (outcome) => {
      const vault = unlocked()
      const pages = new KeyringPages(vault)
      vi.spyOn(vault, 'chooseLoginVault').mockImplementation(
        async (storeId) => {
          vault.selectLoginVault(storeId)
          vault.localVaultPresent = outcome !== 'missing'
          vault.openActiveVault(outcome === 'other' ? 'other' : storeId)
          if (outcome === 'stale') vault.sessionEpoch += 1
          return outcome !== 'failed'
        },
      )
      expect(await pages.selectCardVault('requested')).toBe(
        outcome === 'selected',
      )
    },
  )
})
