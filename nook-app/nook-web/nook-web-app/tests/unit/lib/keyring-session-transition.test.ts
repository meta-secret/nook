import { ok } from 'neverthrow'
import { afterEach, describe, expect, test, vi } from 'vitest'

/** The session lock mark lives in browser session storage, which the WASM
 * build cannot reach here. */
vi.mock('$app-wasm', async (importOriginal) => ({
  ...(await importOriginal<typeof import('$app-wasm')>()),
  set_vault_session_locked: vi.fn(),
}))

import { KeyringSessionTransition } from '$lib/components/devices-access/keyring-session-transition'
import {
  KeyringSwitch,
  KeyringSwitchOutcome,
} from '$lib/components/keyrings/keyring-switch'
import {
  KeyringActionOutcome,
  KeyringControlViewKind,
} from '$lib/vault/keyring-control.svelte'
import {
  DeviceAccessKeyringState,
  DeviceAccessProtectionKind,
  DeviceProtectionStatus,
  NookKeyringLocalAccessKind,
  NookKeyringSetupState,
  NookVaultManager,
  PasskeyKeeperKind,
  type AuthProvidersSnapshot,
  type KeyringControlSnapshot,
  KeyringKeyKind,
} from '$app-wasm'
import {
  DeviceProtectionActions,
  DeviceProtectionActionOutcome,
} from '$lib/vault/device-protection.svelte'
import {
  KeyringDirectoryLoadKind,
  KeyringDirectoryReader,
  KeyringDirectorySelectionKind,
  type KeyringDirectoryView,
} from '$lib/components/devices-access/keyring-directory-view'
import {
  KeyringJoinPurpose,
  KeyringJoinWaitKind,
  KeyringRecoveryKind,
  type KeyringJoinIntent,
} from '$lib/vault/keyring-join-wait'
import { KeyringDirectoryLoader } from '$lib/components/keyrings/keyring-directory-loader.svelte'
import {
  DashboardTimestampKind,
  UnknownDashboardText,
  type DashboardView,
} from '$lib/components/devices-access-dashboard-state'
import { unselectedVaultScope } from '$lib/auth/providers'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

/** A keyring log with no vault. */
const emptyKeyring: KeyringControlSnapshot = {
  keyringId: 'idn_personalide',
  keyringLabel: 'Personal',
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
  vault.clearKeyringProviderSession = vi.fn()
  return vault
}

describe('leaving a keyring', () => {
  test('closes the vault panel left open beside its card', () => {
    const vault = leavingVault()
    vault.vaultPanelStoreId = 'store-qwe'

    // Creating a new keyring, or using another, leaves the prior one: its
    // card must not keep a panel that now belongs to nobody in use.
    new KeyringSessionTransition(vault).clearPriorKeyring()

    expect(vault.vaultPanelStoreId).toBe('')
  })

  test('forgets its keyring log, so its vaults show on no other card', () => {
    const vault = leavingVault()
    vault.keyringControl.view = {
      kind: KeyringControlViewKind.Ready,
      snapshot: emptyKeyring,
    }

    new KeyringSessionTransition(vault).clearPriorKeyring()

    expect(vault.keyringControl.view.kind).toBe(KeyringControlViewKind.Loading)
    expect(vault.keyringControl.snapshot).toBe(false)
  })
})

describe('using another keyring', () => {
  test('reads its own keyring log once its providers load, with a passkey', async () => {
    const vault = VaultStateTestFixture.create()
    const loaded: AuthProvidersSnapshot = {
      providers: [],
      activeVaultStoreId: unselectedVaultScope(),
    }
    vi.spyOn(vault, 'loadProviders').mockResolvedValue(ok(loaded))
    vault.applyActiveProviderCredentials = vi.fn()
    const loadSnapshot = vi
      .spyOn(vault.keyringControl, 'loadSnapshot')
      .mockResolvedValue(ok(KeyringActionOutcome.Completed))

    const outcome = await new KeyringSwitch(vault).loadProviders()

    expect(outcome).toBe(KeyringSwitchOutcome.Unlocked)
    expect(loadSnapshot).toHaveBeenCalledOnce()
  })
})

afterEach(() => vi.restoreAllMocks())

function switchingWorkspace() {
  const vault = VaultStateTestFixture.create()
  VaultStateTestFixture.runStorageImmediately(vault)
  const manager = new NookVaultManager()
  vi.spyOn(vault, 'admitManager').mockReturnValue(ok(manager))
  const keyringId = emptyKeyring.keyringId
  const directory: KeyringDirectoryView = {
    keyrings: [
      {
        keyringId,
        words: [],
        label: 'Previous',
        localAccess: NookKeyringLocalAccessKind.CurrentBrowser,
        setupState: NookKeyringSetupState.Established,
        pendingJoin: false,
        keyKind: KeyringKeyKind.NotOnThisBrowser,
        vaults: [],
        members: [],
      },
    ],
    selection: { kind: KeyringDirectorySelectionKind.Selected, keyringId },
  }
  vault.keyringDirectory = {
    kind: KeyringDirectoryLoadKind.Ready,
    view: directory,
  }
  vault.keyringControl.view = {
    kind: KeyringControlViewKind.Ready,
    snapshot: emptyKeyring,
  }
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  vault.deviceProtectionLockedStatus = DeviceProtectionStatus.Passkey
  const join: KeyringJoinIntent = {
    source: { kind: 'currentProvider' },
    keyringId: 'previous-join',
    label: 'Previous',
  }
  vault.keyringJoin = {
    kind: KeyringJoinWaitKind.Device,
    join,
    purpose: KeyringJoinPurpose.Ask,
  }
  vault.keyringRecovery = { kind: KeyringRecoveryKind.Words, join }
  vault.keyringRecoveryOpen = true
  vault.deviceId = 'previous-device'
  vault.devicePublicKey = 'previous-public-key'
  const loader = new KeyringDirectoryLoader(vault)
  return { manager, vault, directory, loader }
}

test('failed activation keeps the current directory, credentials and membership', async () => {
  const { manager, vault, loader } = switchingWorkspace()
  vi.spyOn(manager, 'activate_local_keyring').mockRejectedValue(
    new Error('unavailable'),
  )
  const outcome = await new KeyringSwitch(vault).to('idn_unavailable')
  expect(outcome).toBe(KeyringSwitchOutcome.Failed)
  expect(loader.currentLabel).toBe('Previous')
  expect(vault.keyringJoin.kind).toBe(KeyringJoinWaitKind.Device)
  expect(vault.keyringRecovery.kind).toBe(KeyringRecoveryKind.Words)
  expect(vault.deviceId).toBe('previous-device')
  expect(vault.devicePublicKey).toBe('previous-public-key')
  expect(vault.keyringControl.snapshot).toEqual(emptyKeyring)
  expect(vault.deviceProtectionStatus).toBe(DeviceProtectionStatus.Unlocked)
  expect(vault.keyringTransitionPending).toBe(false)
})

test('a dismissed passkey leaves the newly selected keyring locked with no previous header or credentials', async () => {
  const { manager, vault, loader } = switchingWorkspace()
  vi.spyOn(manager, 'activate_local_keyring').mockResolvedValue()
  vi.spyOn(manager, 'device_protection_status').mockResolvedValue(
    DeviceProtectionStatus.Passkey,
  )
  vi.spyOn(
    DeviceProtectionActions.prototype,
    'unlockDeviceProtection',
  ).mockResolvedValue(DeviceProtectionActionOutcome.Incomplete)
  const providers = vi.spyOn(vault, 'loadProviders')
  const outcome = await new KeyringSwitch(vault).to('idn_new')
  expect(outcome).toBe(KeyringSwitchOutcome.Locked)
  expect(loader.currentLabel).toBe('')
  expect(vault.keyringControl.snapshot).toBe(false)
  expect(vault.keyringJoin.kind).toBe(KeyringJoinWaitKind.Idle)
  expect(vault.keyringRecovery.kind).toBe(KeyringRecoveryKind.None)
  expect(vault.keyringRecoveryOpen).toBe(false)
  expect(vault.deviceId).toBe('')
  expect(vault.devicePublicKey).toBe('')
  expect(vault.deviceProtectionStatus).toBe(DeviceProtectionStatus.Passkey)
  expect(vault.deviceProtectionLockedStatus).toBe(
    DeviceProtectionStatus.Passkey,
  )
  expect(vault.keyringTransitionPending).toBe(false)
  expect(providers).not.toHaveBeenCalled()
})

test('an outstanding directory read cannot republish the previous keyring after activation', async () => {
  const { vault, directory, loader } = switchingWorkspace()
  const text = new UnknownDashboardText()
  const access: DashboardView = {
    protection: DeviceAccessProtectionKind.PasskeyStandard,
    keyringState: DeviceAccessKeyringState.Unlocked,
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
    .spyOn(KeyringDirectoryReader.prototype, 'load')
    .mockResolvedValue(ok({ directory, access }))
  const outstanding = loader.reload()
  expect(read).toHaveBeenCalledOnce()
  new KeyringSessionTransition(vault).clearPriorKeyring()
  await outstanding
  expect(loader.state.kind).toBe(KeyringDirectoryLoadKind.Loading)
  expect(loader.currentLabel).toBe('')
})

test('a failed protection read after activation has an error state and releases the switch', async () => {
  const { manager, vault, loader } = switchingWorkspace()
  vi.spyOn(manager, 'activate_local_keyring').mockResolvedValue()
  vi.spyOn(manager, 'device_protection_status').mockRejectedValue(
    new Error('storage busy'),
  )
  const prompt = vi.spyOn(
    DeviceProtectionActions.prototype,
    'unlockDeviceProtection',
  )
  expect(await new KeyringSwitch(vault).to('idn_new')).toBe(
    KeyringSwitchOutcome.Failed,
  )
  expect(vault.deviceProtectionLockedStatus).toBe(DeviceProtectionStatus.Error)
  expect(vault.deviceProtectionStatus).toBe(DeviceProtectionStatus.Error)
  expect(loader.currentLabel).toBe('')
  expect(vault.keyringTransitionPending).toBe(false)
  expect(prompt).not.toHaveBeenCalled()
})

test('only one switch reaches storage and a superseded status lookup cannot leave the chooser blocked', async () => {
  const { manager, vault } = switchingWorkspace()
  const activate = vi
    .spyOn(manager, 'activate_local_keyring')
    .mockResolvedValue()
  vi.spyOn(manager, 'device_protection_status').mockImplementation(async () => {
    vault.sessionEpoch += 1
    vault.deviceProtectionStatus = DeviceProtectionStatus.Error
    return DeviceProtectionStatus.Passkey
  })
  const first = new KeyringSwitch(vault).to('idn_first')
  const second = new KeyringSwitch(vault).to('idn_second')
  expect(await second).toBe(KeyringSwitchOutcome.Failed)
  expect(await first).toBe(KeyringSwitchOutcome.Failed)
  expect(activate).toHaveBeenCalledExactlyOnceWith('idn_first')
  expect(vault.deviceProtectionStatus).toBe(DeviceProtectionStatus.Error)
  expect(vault.keyringTransitionPending).toBe(false)
})
