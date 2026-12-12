import { ok } from 'neverthrow'
import { afterEach, describe, expect, test, vi } from 'vitest'

/** The session lock mark lives in browser session storage, which the WASM
 * build cannot reach here. */
vi.mock('$app-wasm', async (importOriginal) => ({
  ...(await importOriginal<typeof import('$app-wasm')>()),
  set_vault_session_locked: vi.fn(),
}))

import { IdentitySessionTransition } from '$lib/components/devices-access/identity-session-transition'
import {
  IdentitySwitch,
  IdentitySwitchOutcome,
} from '$lib/components/identities/identity-switch'
import {
  IdentityActionOutcome,
  IdentityControlViewKind,
} from '$lib/vault/identity-control.svelte'
import {
  DeviceAccessIdentityState,
  DeviceAccessProtectionKind,
  DeviceProtectionStatus,
  NookIdentityLocalAccessKind,
  NookIdentitySetupState,
  NookVaultManager,
  PasskeyKeeperKind,
  type AuthProvidersSnapshot,
  type IdentityControlSnapshot,
} from '$app-wasm'
import {
  DeviceProtectionActions,
  DeviceProtectionActionOutcome,
} from '$lib/vault/device-protection.svelte'
import {
  IdentityDirectoryLoadKind,
  IdentityDirectoryReader,
  IdentityDirectorySelectionKind,
  type IdentityDirectoryView,
} from '$lib/components/devices-access/identity-directory-view'
import {
  IdentityJoinPurpose,
  IdentityJoinWaitKind,
  KeyringRecoveryKind,
  type IdentityJoinIntent,
} from '$lib/vault/identity-join-wait'
import { IdentityDirectoryLoader } from '$lib/components/identities/identity-directory-loader.svelte'
import {
  DashboardTimestampKind,
  UnknownDashboardText,
  type DashboardView,
} from '$lib/components/devices-access-dashboard-state'
import { unselectedVaultScope } from '$lib/auth/providers'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

/** A keyring log with no vault. */
const emptyKeyring: IdentityControlSnapshot = {
  identityId: 'idn_personalide',
  identityLabel: 'Personal',
  standing: 'member',
  members: [],
  devices: [],
  deviceCount: 0,
  creation: { state: 'Unavailable' },
  extensionOnThisDevice: 'notJoined',
  joinRequests: [],
  vaults: [],
  mounts: [],
  recoveryPassphrases: [],
}

function leavingVault() {
  const vault = VaultStateTestFixture.create()
  vault.clearUnlockedSession = vi.fn()
  vault.clearIdentityProviderSession = vi.fn()
  return vault
}

describe('leaving an identity', () => {
  test('closes the vault panel left open beside its card', () => {
    const vault = leavingVault()
    vault.vaultPanelStoreId = 'store-qwe'

    // Creating a new identity, or using another, leaves the prior one: its
    // card must not keep a panel that now belongs to nobody in use.
    new IdentitySessionTransition(vault).clearPriorIdentity()

    expect(vault.vaultPanelStoreId).toBe('')
  })

  test('forgets its keyring log, so its vaults show on no other card', () => {
    const vault = leavingVault()
    vault.identityControl.view = {
      kind: IdentityControlViewKind.Ready,
      snapshot: emptyKeyring,
    }

    new IdentitySessionTransition(vault).clearPriorIdentity()

    expect(vault.identityControl.view.kind).toBe(
      IdentityControlViewKind.Loading,
    )
    expect(vault.identityControl.snapshot).toBe(false)
  })
})

describe('using another identity', () => {
  test('reads its own keyring log once its providers load, with a passkey as with a PIN', async () => {
    const vault = VaultStateTestFixture.create()
    const loaded: AuthProvidersSnapshot = {
      providers: [],
      activeVaultStoreId: unselectedVaultScope(),
    }
    vi.spyOn(vault, 'loadProviders').mockResolvedValue(ok(loaded))
    vault.applyActiveProviderCredentials = vi.fn()
    const loadSnapshot = vi
      .spyOn(vault.identityControl, 'loadSnapshot')
      .mockResolvedValue(ok(IdentityActionOutcome.Completed))

    const outcome = await new IdentitySwitch(vault).loadProviders()

    expect(outcome).toBe(IdentitySwitchOutcome.Unlocked)
    expect(loadSnapshot).toHaveBeenCalledOnce()
  })
})

afterEach(() => vi.restoreAllMocks())

function switchingWorkspace() {
  const vault = VaultStateTestFixture.create()
  VaultStateTestFixture.runStorageImmediately(vault)
  const manager = new NookVaultManager()
  vi.spyOn(vault, 'admitManager').mockReturnValue(ok(manager))
  const identityId = emptyKeyring.identityId
  const directory: IdentityDirectoryView = {
    identities: [
      {
        identityId,
        words: [],
        label: 'Previous',
        localAccess: NookIdentityLocalAccessKind.CurrentBrowser,
        setupState: NookIdentitySetupState.Established,
        pendingJoin: false,
        vaults: [],
        members: [],
      },
    ],
    selection: { kind: IdentityDirectorySelectionKind.Selected, identityId },
  }
  vault.identityDirectory = {
    kind: IdentityDirectoryLoadKind.Ready,
    view: directory,
  }
  vault.identityControl.view = {
    kind: IdentityControlViewKind.Ready,
    snapshot: emptyKeyring,
  }
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  vault.deviceProtectionLockedStatus = DeviceProtectionStatus.Pin
  const join: IdentityJoinIntent = {
    source: { kind: 'currentProvider' },
    identityId: 'previous-join',
    label: 'Previous',
  }
  vault.identityJoin = {
    kind: IdentityJoinWaitKind.Device,
    join,
    purpose: IdentityJoinPurpose.Ask,
  }
  vault.keyringRecovery = { kind: KeyringRecoveryKind.Words, join }
  vault.keyringRecoveryOpen = true
  vault.deviceId = 'previous-device'
  vault.devicePublicKey = 'previous-public-key'
  const loader = new IdentityDirectoryLoader(vault)
  return { manager, vault, directory, loader }
}

test('failed activation keeps the current directory, credentials and membership', async () => {
  const { manager, vault, loader } = switchingWorkspace()
  vi.spyOn(manager, 'activate_local_identity').mockRejectedValue(
    new Error('unavailable'),
  )
  const outcome = await new IdentitySwitch(vault).to('idn_unavailable')
  expect(outcome).toBe(IdentitySwitchOutcome.Failed)
  expect(loader.currentLabel).toBe('Previous')
  expect(vault.identityJoin.kind).toBe(IdentityJoinWaitKind.Device)
  expect(vault.keyringRecovery.kind).toBe(KeyringRecoveryKind.Words)
  expect(vault.deviceId).toBe('previous-device')
  expect(vault.devicePublicKey).toBe('previous-public-key')
  expect(vault.identityControl.snapshot).toEqual(emptyKeyring)
  expect(vault.deviceProtectionStatus).toBe(DeviceProtectionStatus.Unlocked)
  expect(vault.identityTransitionPending).toBe(false)
})

test('a dismissed passkey leaves the newly selected keyring locked with no previous header or credentials', async () => {
  const { manager, vault, loader } = switchingWorkspace()
  vi.spyOn(manager, 'activate_local_identity').mockResolvedValue()
  vi.spyOn(manager, 'device_protection_status').mockResolvedValue(
    DeviceProtectionStatus.Passkey,
  )
  vi.spyOn(
    DeviceProtectionActions.prototype,
    'unlockDeviceProtection',
  ).mockResolvedValue(DeviceProtectionActionOutcome.Incomplete)
  const providers = vi.spyOn(vault, 'loadProviders')
  const outcome = await new IdentitySwitch(vault).to('idn_new')
  expect(outcome).toBe(IdentitySwitchOutcome.Locked)
  expect(loader.currentLabel).toBe('')
  expect(vault.identityControl.snapshot).toBe(false)
  expect(vault.identityJoin.kind).toBe(IdentityJoinWaitKind.Idle)
  expect(vault.keyringRecovery.kind).toBe(KeyringRecoveryKind.None)
  expect(vault.keyringRecoveryOpen).toBe(false)
  expect(vault.deviceId).toBe('')
  expect(vault.devicePublicKey).toBe('')
  expect(vault.deviceProtectionStatus).toBe(DeviceProtectionStatus.Passkey)
  expect(vault.deviceProtectionLockedStatus).toBe(
    DeviceProtectionStatus.Passkey,
  )
  expect(vault.identityTransitionPending).toBe(false)
  expect(providers).not.toHaveBeenCalled()
})

test('an outstanding directory read cannot republish the previous keyring after activation', async () => {
  const { vault, directory, loader } = switchingWorkspace()
  const text = new UnknownDashboardText()
  const access: DashboardView = {
    protection: DeviceAccessProtectionKind.PasskeyStandard,
    identityState: DeviceAccessIdentityState.Unlocked,
    deviceId: text,
    credentialId: text,
    passkeyName: text,
    providerLabel: text,
    createdAt: { kind: DashboardTimestampKind.Unavailable },
    lastUsedAt: { kind: DashboardTimestampKind.Unavailable },
    keeper: PasskeyKeeperKind.ProtonPass,
    vaults: [],
  }
  const read = vi
    .spyOn(IdentityDirectoryReader.prototype, 'load')
    .mockResolvedValue(ok({ directory, access }))
  const outstanding = loader.reload()
  expect(read).toHaveBeenCalledOnce()
  new IdentitySessionTransition(vault).clearPriorIdentity()
  await outstanding
  expect(loader.state.kind).toBe(IdentityDirectoryLoadKind.Loading)
  expect(loader.currentLabel).toBe('')
})

test('a failed protection read after activation has an error state and releases the switch', async () => {
  const { manager, vault, loader } = switchingWorkspace()
  vi.spyOn(manager, 'activate_local_identity').mockResolvedValue()
  vi.spyOn(manager, 'device_protection_status').mockRejectedValue(
    new Error('storage busy'),
  )
  const prompt = vi.spyOn(
    DeviceProtectionActions.prototype,
    'unlockDeviceProtection',
  )
  expect(await new IdentitySwitch(vault).to('idn_new')).toBe(
    IdentitySwitchOutcome.Failed,
  )
  expect(vault.deviceProtectionLockedStatus).toBe(DeviceProtectionStatus.Error)
  expect(vault.deviceProtectionStatus).toBe(DeviceProtectionStatus.Error)
  expect(loader.currentLabel).toBe('')
  expect(vault.identityTransitionPending).toBe(false)
  expect(prompt).not.toHaveBeenCalled()
})

test('only one switch reaches storage and a superseded status lookup cannot leave the chooser blocked', async () => {
  const { manager, vault } = switchingWorkspace()
  const activate = vi
    .spyOn(manager, 'activate_local_identity')
    .mockResolvedValue()
  vi.spyOn(manager, 'device_protection_status').mockImplementation(async () => {
    vault.sessionEpoch += 1
    vault.deviceProtectionStatus = DeviceProtectionStatus.Pin
    return DeviceProtectionStatus.Passkey
  })
  const first = new IdentitySwitch(vault).to('idn_first')
  const second = new IdentitySwitch(vault).to('idn_second')
  expect(await second).toBe(IdentitySwitchOutcome.Failed)
  expect(await first).toBe(IdentitySwitchOutcome.Failed)
  expect(activate).toHaveBeenCalledExactlyOnceWith('idn_first')
  expect(vault.deviceProtectionStatus).toBe(DeviceProtectionStatus.Pin)
  expect(vault.identityTransitionPending).toBe(false)
})
