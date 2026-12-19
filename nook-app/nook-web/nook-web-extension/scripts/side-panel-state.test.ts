import { describe, expect, test } from 'bun:test'
import { I18N_KEYS } from '../../nook-web-shared/src/generated/i18n-keys'
import {
  DeviceProtectionStatus,
  ExtensionSessionDeviceStateKind,
  type ExtensionSessionDeviceState,
} from '../src/lib/nook-wasm'
import {
  PairedVaultsLoadKind,
  type PairedVaultGroup,
  type PairedVaultSummary,
  type PairedVaultsLoad,
} from '../src/lib/paired-vaults'
import {
  KeyringSyncKind,
  PopupInitializationPhase,
} from '../src/popup/popup-app-state'
import {
  SidePanelCeremonyKind,
  SidePanelChipKind,
  SidePanelChipState,
  SidePanelContinuity,
  SidePanelGateIcon,
  SidePanelKeyringRelation,
  SidePanelLockReasonKind,
  SidePanelPageKind,
  SidePanelReadFreshness,
  SidePanelReadSequence,
  SidePanelSessionControls,
  SidePanelVaultsKind,
  SidePanelViewKind,
  SidePanelViews,
  type SidePanelView,
} from '../src/side-panel/side-panel-state'

const activeDevice: ExtensionSessionDeviceState = {
  kind: ExtensionSessionDeviceStateKind.Active,
  device: {
    deviceId: 'device-personal',
    devicePublicKey: 'public',
    deviceSigningPublicKey: 'signing',
  },
}

const personalVault: PairedVaultSummary = {
  vaultStoreId: 'store-personal',
  vaultName: 'Personal',
  keyringLabel: 'Me',
  deviceId: 'device-personal',
  isDefault: true,
  fillsPasswords: true,
  managesPasskeys: false,
}

const workVault: PairedVaultSummary = {
  ...personalVault,
  vaultStoreId: 'store-work',
  vaultName: 'Work',
  keyringLabel: 'Acme',
  deviceId: 'device-work',
  isDefault: false,
}

function unlockedView(): SidePanelView {
  const request: Parameters<typeof SidePanelViews.unlocked>[0] = {
    device: activeDevice,
  }
  return SidePanelViews.unlocked(request)
}

describe('side panel views', () => {
  test('setup, passkey and unlocked statuses each get their own view', () => {
    expect(SidePanelViews.kind(DeviceProtectionStatus.Missing)).toBe(
      SidePanelViewKind.Setup,
    )
    expect(SidePanelViews.kind(DeviceProtectionStatus.Passkey)).toBe(
      SidePanelViewKind.PasskeyLocked,
    )
    expect(SidePanelViews.kind(DeviceProtectionStatus.Unlocked)).toBe(
      SidePanelViewKind.Unlocked,
    )
  })

  test('a status read error is a failure, never an invitation to set up again', () => {
    for (const status of [
      DeviceProtectionStatus.Error,
      DeviceProtectionStatus.Unknown,
      DeviceProtectionStatus.Loading,
    ]) {
      expect(SidePanelViews.kind(status)).toBe(SidePanelViewKind.Failure)
      const request: Parameters<typeof SidePanelViews.locked>[0] = {
        status,
        reason: SidePanelLockReasonKind.None,
      }
      expect(SidePanelViews.locked(request)).toEqual({
        kind: SidePanelViewKind.Failure,
        phase: PopupInitializationPhase.DeviceProtectionStatus,
      })
    }
  })

  test('relocking a device passphrase key only offers its own ceremony', () => {
    const request: Parameters<typeof SidePanelViews.locked>[0] = {
      status: DeviceProtectionStatus.DevicePassphrase,
      reason: SidePanelLockReasonKind.None,
    }
    const view = SidePanelViews.locked(request)
    expect(view.kind).toBe(SidePanelViewKind.DevicePassphraseLocked)
    expect(SidePanelViews.ceremony(view)).toEqual({
      kind: SidePanelCeremonyKind.Shown,
      icon: SidePanelGateIcon.DevicePassphraseLocked,
      status: DeviceProtectionStatus.DevicePassphrase,
      reason: SidePanelLockReasonKind.None,
    })
    expect(SidePanelViews.sessionControls(view.kind)).toBe(
      SidePanelSessionControls.Hidden,
    )
  })

  test('a Fill that found the extension locked says so on the locked view', () => {
    const request: Parameters<typeof SidePanelViews.locked>[0] = {
      status: DeviceProtectionStatus.Passkey,
      reason: SidePanelLockReasonKind.FillLocked,
    }
    const view = SidePanelViews.locked(request)
    expect(view).toEqual({
      kind: SidePanelViewKind.PasskeyLocked,
      reason: SidePanelLockReasonKind.FillLocked,
    })
    expect(SidePanelViews.ceremony(view)).toEqual({
      kind: SidePanelCeremonyKind.Shown,
      icon: SidePanelGateIcon.PasskeyLocked,
      status: DeviceProtectionStatus.Passkey,
      reason: SidePanelLockReasonKind.FillLocked,
    })
  })

  test('setup and unlock run the shared ceremony in place', () => {
    const setup: SidePanelView = {
      kind: SidePanelViewKind.Setup,
      status: DeviceProtectionStatus.Missing,
    }
    expect(SidePanelViews.ceremony(setup)).toEqual({
      kind: SidePanelCeremonyKind.Shown,
      icon: SidePanelGateIcon.Setup,
      status: DeviceProtectionStatus.Missing,
      reason: SidePanelLockReasonKind.None,
    })
    const passkey: SidePanelView = {
      kind: SidePanelViewKind.PasskeyLocked,
      reason: SidePanelLockReasonKind.None,
    }
    expect(SidePanelViews.ceremony(passkey)).toEqual({
      kind: SidePanelCeremonyKind.Shown,
      icon: SidePanelGateIcon.PasskeyLocked,
      status: DeviceProtectionStatus.Passkey,
      reason: SidePanelLockReasonKind.None,
    })
    expect(SidePanelViews.ceremony(unlockedView()).kind).toBe(
      SidePanelCeremonyKind.None,
    )
  })

  test('the header tags the state in text, and the failure view tags none', () => {
    expect(SidePanelViews.chip(SidePanelViewKind.Setup)).toEqual({
      kind: SidePanelChipKind.Shown,
      state: SidePanelChipState.Setup,
      label: I18N_KEYS.ExtensionActionStateSetup,
    })
    expect(SidePanelViews.chip(SidePanelViewKind.PasskeyLocked)).toEqual({
      kind: SidePanelChipKind.Shown,
      state: SidePanelChipState.Locked,
      label: I18N_KEYS.ExtensionActionStateLocked,
    })
    expect(SidePanelViews.chip(SidePanelViewKind.Unlocked)).toEqual({
      kind: SidePanelChipKind.Shown,
      state: SidePanelChipState.Unlocked,
      label: I18N_KEYS.ExtensionActionStateUnlocked,
    })
    expect(SidePanelViews.chip(SidePanelViewKind.Failure).kind).toBe(
      SidePanelChipKind.Hidden,
    )
  })

  test('Lock and All connections appear only once unlocked', () => {
    expect(SidePanelViews.sessionControls(SidePanelViewKind.Unlocked)).toBe(
      SidePanelSessionControls.Shown,
    )
    for (const kind of [
      SidePanelViewKind.Setup,
      SidePanelViewKind.PasskeyLocked,
      SidePanelViewKind.Failure,
    ]) {
      expect(SidePanelViews.sessionControls(kind)).toBe(
        SidePanelSessionControls.Hidden,
      )
    }
    // All connections waits for connected keyrings to list.
    const site = SidePanelPageKind.Site
    expect(SidePanelViews.footer({ view: unlockedView(), page: site })).toBe(
      SidePanelSessionControls.Hidden,
    )
    const none: SidePanelView = {
      kind: SidePanelViewKind.Unlocked,
      device: activeDevice,
      vaults: { kind: SidePanelVaultsKind.NoVault },
      keyringSync: { kind: KeyringSyncKind.Idle },
    }
    expect(SidePanelViews.footer({ view: none, page: site })).toBe(
      SidePanelSessionControls.Hidden,
    )
    const paired: SidePanelView = {
      ...none,
      vaults: { kind: SidePanelVaultsKind.Paired, groups: [] },
    }
    expect(SidePanelViews.footer({ view: paired, page: site })).toBe(
      SidePanelSessionControls.Shown,
    )
    // All connections has its own Back, so the footer leaves.
    expect(
      SidePanelViews.footer({
        view: paired,
        page: SidePanelPageKind.Connections,
      }),
    ).toBe(SidePanelSessionControls.Hidden)
  })

  test('All connections shows only while connected keyrings are listed', () => {
    const connections = SidePanelPageKind.Connections
    const paired: SidePanelView = {
      kind: SidePanelViewKind.Unlocked,
      device: activeDevice,
      vaults: { kind: SidePanelVaultsKind.Paired, groups: [] },
      keyringSync: { kind: KeyringSyncKind.Idle },
    }
    expect(SidePanelViews.page({ view: paired, page: connections })).toBe(
      connections,
    )
    expect(
      SidePanelViews.page({ view: paired, page: SidePanelPageKind.Site }),
    ).toBe(SidePanelPageKind.Site)
    // A reload that loses the list, or a lock, falls back to This site.
    for (const view of [
      { ...paired, vaults: { kind: SidePanelVaultsKind.Loading } },
      { ...paired, vaults: { kind: SidePanelVaultsKind.Failed } },
      {
        kind: SidePanelViewKind.PasskeyLocked,
        reason: SidePanelLockReasonKind.None,
      },
    ] as const satisfies readonly SidePanelView[]) {
      expect(SidePanelViews.page({ view, page: connections })).toBe(
        SidePanelPageKind.Site,
      )
    }
  })
})

describe('side panel continuity', () => {
  test('a status read elsewhere replaces the view only when its kind changes', () => {
    const passkey: SidePanelView = {
      kind: SidePanelViewKind.PasskeyLocked,
      reason: SidePanelLockReasonKind.None,
    }
    const same: Parameters<typeof SidePanelViews.continuity>[0] = {
      view: passkey,
      status: DeviceProtectionStatus.Passkey,
    }
    expect(SidePanelViews.continuity(same)).toBe(SidePanelContinuity.Same)
    const unlockedElsewhere: Parameters<typeof SidePanelViews.continuity>[0] = {
      view: passkey,
      status: DeviceProtectionStatus.Unlocked,
    }
    expect(SidePanelViews.continuity(unlockedElsewhere)).toBe(
      SidePanelContinuity.Changed,
    )
  })

  test('setup follows the protected status when a passkey was created elsewhere', () => {
    const lockedRequest: Parameters<typeof SidePanelViews.locked>[0] = {
      status: DeviceProtectionStatus.Missing,
      reason: SidePanelLockReasonKind.None,
    }
    const setup = SidePanelViews.locked(lockedRequest)
    const passkeyRead: Parameters<typeof SidePanelViews.continuity>[0] = {
      view: setup,
      status: DeviceProtectionStatus.Passkey,
    }
    expect(SidePanelViews.continuity(passkeyRead)).toBe(
      SidePanelContinuity.Changed,
    )
  })
})

describe('side panel vaults', () => {
  test('an unreadable vault list is a failure, not "no keyring connected"', () => {
    const unavailable: PairedVaultsLoad = {
      kind: PairedVaultsLoadKind.Unavailable,
    }
    expect(SidePanelViews.vaults(unavailable)).toEqual({
      kind: SidePanelVaultsKind.Failed,
    })
    const empty: PairedVaultsLoad = {
      kind: PairedVaultsLoadKind.Ready,
      connections: { keyrings: [], vaults: [] },
    }
    expect(SidePanelViews.vaults(empty)).toEqual({
      kind: SidePanelVaultsKind.NoVault,
    })
  })

  test('a keyring joined with no vault yet is connected', () => {
    const joinedOnly: PairedVaultsLoad = {
      kind: PairedVaultsLoadKind.Ready,
      connections: {
        keyrings: [{ keyringLabel: 'Me', deviceId: 'device-personal' }],
        vaults: [],
      },
    }
    const keyring: PairedVaultGroup = {
      keyringLabel: 'Me',
      deviceId: 'device-personal',
      vaults: [],
    }
    const vaults = SidePanelViews.vaults(joinedOnly)
    expect(vaults).toEqual({
      kind: SidePanelVaultsKind.Paired,
      groups: [keyring],
    })
    // The connected keyring is the unlocked one, and All connections lists it.
    const relation: Parameters<typeof SidePanelViews.keyringRelation>[0] = {
      group: keyring,
      device: activeDevice,
    }
    expect(SidePanelViews.keyringRelation(relation)).toBe(
      SidePanelKeyringRelation.Current,
    )
    const view: SidePanelView = {
      kind: SidePanelViewKind.Unlocked,
      device: activeDevice,
      vaults,
      keyringSync: { kind: KeyringSyncKind.Idle },
    }
    const connections = SidePanelPageKind.Connections
    expect(SidePanelViews.page({ view, page: connections })).toBe(connections)
  })

  test('paired vaults are grouped by keyring in the order they arrive', () => {
    const ready: PairedVaultsLoad = {
      kind: PairedVaultsLoadKind.Ready,
      connections: {
        // A keyring that has a paired vault is listed with it, once.
        keyrings: [{ keyringLabel: 'Acme', deviceId: 'device-work' }],
        vaults: [personalVault, workVault],
      },
    }
    const personal: PairedVaultGroup = {
      keyringLabel: 'Me',
      deviceId: 'device-personal',
      vaults: [personalVault],
    }
    const work: PairedVaultGroup = {
      keyringLabel: 'Acme',
      deviceId: 'device-work',
      vaults: [workVault],
    }
    expect(SidePanelViews.vaults(ready)).toEqual({
      kind: SidePanelVaultsKind.Paired,
      groups: [personal, work],
    })
    const current: Parameters<typeof SidePanelViews.keyringRelation>[0] = {
      group: personal,
      device: activeDevice,
    }
    const other: Parameters<typeof SidePanelViews.keyringRelation>[0] = {
      group: work,
      device: activeDevice,
    }
    expect(SidePanelViews.keyringRelation(current)).toBe(
      SidePanelKeyringRelation.Current,
    )
    expect(SidePanelViews.keyringRelation(other)).toBe(
      SidePanelKeyringRelation.Other,
    )
    const locked: Parameters<typeof SidePanelViews.keyringRelation>[0] = {
      group: personal,
      device: { kind: ExtensionSessionDeviceStateKind.Locked },
    }
    expect(SidePanelViews.keyringRelation(locked)).toBe(
      SidePanelKeyringRelation.Other,
    )
  })

  test("a This site section is current only when the unlocked keyring's loaded group holds its vault", () => {
    const familyVault: PairedVaultSummary = {
      ...personalVault,
      vaultStoreId: 'store-family',
      vaultName: 'Family',
      isDefault: false,
    }
    const groups: PairedVaultGroup[] = [
      {
        keyringLabel: 'Me',
        deviceId: 'device-personal',
        vaults: [personalVault, familyVault],
      },
      { keyringLabel: 'Acme', deviceId: 'device-work', vaults: [workVault] },
    ]
    const locked: ExtensionSessionDeviceState = {
      kind: ExtensionSessionDeviceStateKind.Locked,
    }
    type SectionRelationCase = {
      readonly request: Parameters<typeof SidePanelViews.sectionRelation>[0]
      readonly relation: SidePanelKeyringRelation
    }
    const cases: readonly SectionRelationCase[] = [
      // Every vault of the unlocked keyring is current, not only its first.
      {
        request: {
          vaultStoreId: 'store-personal',
          groups,
          device: activeDevice,
        },
        relation: SidePanelKeyringRelation.Current,
      },
      {
        request: { vaultStoreId: 'store-family', groups, device: activeDevice },
        relation: SidePanelKeyringRelation.Current,
      },
      {
        request: { vaultStoreId: 'store-work', groups, device: activeDevice },
        relation: SidePanelKeyringRelation.Other,
      },
      // A vault no loaded group holds is not claimed for the unlocked keyring.
      {
        request: {
          vaultStoreId: 'store-unloaded',
          groups,
          device: activeDevice,
        },
        relation: SidePanelKeyringRelation.Other,
      },
      {
        request: {
          vaultStoreId: 'store-personal',
          groups: [],
          device: activeDevice,
        },
        relation: SidePanelKeyringRelation.Other,
      },
      // A locked extension has no current keyring.
      {
        request: { vaultStoreId: 'store-personal', groups, device: locked },
        relation: SidePanelKeyringRelation.Other,
      },
    ]
    for (const { request, relation } of cases) {
      expect(SidePanelViews.sectionRelation(request)).toBe(relation)
    }
  })
})

describe('side panel read ordering', () => {
  test('a late answer for an earlier read never paints over a newer one', () => {
    const reads = new SidePanelReadSequence()
    const first = reads.begin()
    const second = reads.begin()
    expect(first.freshness()).toBe(SidePanelReadFreshness.Stale)
    expect(second.freshness()).toBe(SidePanelReadFreshness.Current)
  })

  test('a change made in the panel outdates reads already in flight', () => {
    const reads = new SidePanelReadSequence()
    const inFlight = reads.begin()
    reads.invalidate()
    expect(inFlight.freshness()).toBe(SidePanelReadFreshness.Stale)
  })
})
