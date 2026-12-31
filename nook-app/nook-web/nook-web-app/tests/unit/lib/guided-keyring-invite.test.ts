import { isDeepStrictEqual } from 'node:util'
import { afterEach, beforeAll, expect, test, vi } from 'vitest'
import { ok } from 'neverthrow'
import initNookWasm, {
  DeviceProtectionStatus,
  NookVaultManager,
  s3_provider_draft,
  type AuthProvidersSnapshot,
  type KeyringControlSnapshot,
  type StorageProvider,
} from '$app-wasm'
import { en } from '../../fixtures/locales'
import {
  KeyringSwitch,
  KeyringSwitchOutcome,
} from '$lib/components/keyrings/keyring-switch'
import {
  DeviceProtectionActionOutcome,
  DeviceProtectionActions,
} from '$lib/vault/device-protection.svelte'
import { WorkspaceLocation } from '$lib/app/workspace-route'
import { scopedProviderVault } from '$lib/auth/providers'
import {
  GuidedKeyringInviteActions,
  GuidedKeyringInvitePhase,
} from '$lib/vault/guided-keyring-invite'
import { saveCurrentKeyringCloud } from '$lib/vault/guided-keyring-cloud'
import { KeyringActionOutcome } from '$lib/vault/keyring-control.svelte'
import {
  ProviderRowFixture,
  type ProviderRowRequest,
} from '../provider-fixtures'
import { S3ConnectionFixture } from '../s3-connection-fixture'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

beforeAll(async () => {
  await initNookWasm()
})
afterEach(() => {
  window.history.replaceState({}, '', '/setup')
  vi.restoreAllMocks()
})

const member: KeyringControlSnapshot = {
  keyringId: 'idn_familyabc',
  keyringLabel: 'Family',
  standing: 'member',
  members: [],
  devices: [],
  deviceCount: 1,
  creation: { state: 'Unavailable' },
  extensionOnThisDevice: 'notJoined',
  joinRequests: [],
  vaults: [],
  mounts: [],
  recoveryPassphrases: [],
}
const savedCloud = ProviderRowFixture.s3(
  ProviderRowFixture.unscoped('saved-cloud'),
)
const sibling = ProviderRowFixture.github(
  ProviderRowFixture.unscoped('other-cloud'),
)

function keyring(rows: StorageProvider[] = [savedCloud, sibling]) {
  const vault = VaultStateTestFixture.create()
  const manager = new NookVaultManager()
  vault.openManager(manager)
  VaultStateTestFixture.runStorageImmediately(vault)
  vault.enqueueProviderWrite = async (operation) => operation()
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  vault.openActiveVault('original-store')
  let sealed: AuthProvidersSnapshot = {
    providers: rows,
    activeVaultStoreId: { state: 'storeId', value: 'original-store' },
  }
  vi.spyOn(manager, 'load_auth_providers_snapshot').mockImplementation(
    async () => sealed,
  )
  const persist = vi
    .spyOn(manager, 'save_auth_providers_snapshot')
    .mockImplementation(async (snapshot) => {
      sealed = snapshot
    })
  vi.spyOn(manager, 'keyring_control_snapshot').mockResolvedValue(member)
  vi.spyOn(manager, 'keyring_replication_providers').mockImplementation(
    async (snapshot) => snapshot,
  )
  const publish = vi
    .spyOn(vault.keyringControl, 'syncWithMounts')
    .mockResolvedValue(ok(KeyringActionOutcome.Completed))
  const actions = new GuidedKeyringInviteActions(vault)
  return { actions, vault, manager, persist, publish, read: () => sealed }
}

test('restoring a scoped room unlocks only on demand, verifies its mounted member, and performs no writes', async () => {
  const { actions, vault, persist, publish } = keyring()
  const invite: Parameters<typeof WorkspaceLocation.keyringInvite>[0] = {
    keyringId: member.keyringId,
    mountId: savedCloud.id,
  }
  WorkspaceLocation.keyringInvite(invite).navigate()
  vault.deviceProtectionStatus = DeviceProtectionStatus.Passkey
  await actions.restore()
  expect(vault.guidedKeyringInvite).toMatchObject({
    phase: 'unlock',
    keyringId: member.keyringId,
  })
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  const opened = vi.spyOn(vault, 'openActiveVault')
  await actions.retry()
  expect(vault.guidedKeyringInvite).toMatchObject({
    phase: 'ready',
    mountId: savedCloud.id,
    label: member.keyringLabel,
  })
  expect(opened).not.toHaveBeenCalled()
  expect(vault.issuedEnrollment).toBe(false)
  expect(persist).not.toHaveBeenCalled()
  expect(publish).not.toHaveBeenCalled()
})

test.each([
  ['idn_otherkeyring', savedCloud.id],
  [member.keyringId, 'unsealed'],
])(
  'a URL naming a different keyring or mount cannot publish or issue',
  async (keyringId, mountId) => {
    const { actions, vault, persist, publish } = keyring()
    const invite: Parameters<typeof WorkspaceLocation.keyringInvite>[0] = {
      keyringId,
      mountId,
    }
    WorkspaceLocation.keyringInvite(invite).navigate()
    await actions.restore()
    expect(vault.guidedKeyringInvite).toMatchObject({ phase: 'failed' })
    expect(vault.issuedEnrollment).toBe(false)
    expect(persist).not.toHaveBeenCalled()
    expect(publish).not.toHaveBeenCalled()
  },
)

test('selecting a configured cloud preserves a browser row with its ID and the active vault', async () => {
  const local: ProviderRowRequest = {
    id: savedCloud.id,
    storeId: scopedProviderVault('original-store'),
  }
  const rows: StorageProvider[] = [
    ProviderRowFixture.local(local),
    savedCloud,
    sibling,
  ]
  const { vault, persist, read } = keyring(rows)
  const configuration = S3ConnectionFixture.configuration()
  const selected: Parameters<typeof saveCurrentKeyringCloud>[0] = {
    vault,
    keyringId: member.keyringId,
    draft: s3_provider_draft(configuration),
    source: { kind: 's3', configuration },
    current: () => true,
  }
  const before = read()
  expect((await saveCurrentKeyringCloud(selected))._unsafeUnwrap()).toBe(
    savedCloud.id,
  )
  expect(isDeepStrictEqual(read(), before)).toBe(true)
  expect(persist.mock.calls.length).toBe(1)
  expect(vault.activeVault).toEqual({ kind: 'open', storeId: 'original-store' })
})

test('a second mount with the selected cloud ID blocks the invite before saving or publishing', async () => {
  const folder = ProviderRowFixture.localFolder(
    ProviderRowFixture.unscoped(savedCloud.id),
  )
  const rows: StorageProvider[] = [folder, savedCloud, sibling]
  const { actions, vault, persist, publish, read } = keyring(rows)
  const before = read()
  await actions.begin(selectedMember())
  const invite = vault.guidedKeyringInvite
  expect(invite && invite.phase).toBe(GuidedKeyringInvitePhase.Failed)
  expect(persist.mock.calls.length).toBe(0)
  expect(publish.mock.calls.length).toBe(0)
  expect(isDeepStrictEqual(read(), before)).toBe(true)
  expect(isDeepStrictEqual(vault.providers, rows)).toBe(true)
})

test('leaving Step 02 during the native read discards the selected cloud and the delayed transition', async () => {
  const { actions, vault, manager, persist, publish } = keyring()
  const configuration = S3ConnectionFixture.configuration()
  const cloud: Parameters<GuidedKeyringInviteActions['begin']>[0] = {
    keyringId: member.keyringId,
    label: member.keyringLabel,
    switchKeyring: false,
    cloud: {
      draft: s3_provider_draft(configuration),
      source: { kind: 's3', configuration },
    },
  }
  let resume: () => void = () => {
    throw new Error('Pending read did not start')
  }
  const pending = new Promise<void>((resolve) => {
    resume = resolve
  })
  const fetch = vi
    .spyOn(manager, 'load_auth_providers_snapshot')
    .mockImplementation(async () => {
      await pending
      return { providers: [], activeVaultStoreId: { state: 'unselected' } }
    })
  window.history.replaceState({}, '', '/setup?step=cloud')
  const selection = actions.begin(cloud)
  await vi.waitFor(() => expect(fetch).toHaveBeenCalled())
  window.history.replaceState({}, '', '/setup')
  await actions.restore()
  resume()
  await selection
  expect(vault.guidedKeyringInvite).toBe(false)
  expect(window.location.search).toBe('')
  expect(persist).not.toHaveBeenCalled()
  expect(publish).not.toHaveBeenCalled()
})

test('an additional selected cloud is sealed once and retry preserves the original provider row', async () => {
  const { vault, read } = keyring([sibling])
  const configuration = S3ConnectionFixture.configuration()
  const selection: Parameters<typeof saveCurrentKeyringCloud>[0] = {
    vault,
    keyringId: member.keyringId,
    draft: s3_provider_draft(configuration),
    source: { kind: 's3', configuration },
    current: () => true,
  }
  const added = (await saveCurrentKeyringCloud(selection))._unsafeUnwrap()
  const retry = (await saveCurrentKeyringCloud(selection))._unsafeUnwrap()
  expect(retry).toBe(added)
  expect(read().providers.map((row) => row.id)).toEqual([sibling.id, added])
  expect(read().providers[0]).toEqual(sibling)
})

function selectedMember(
  switchKeyring = false,
): Parameters<GuidedKeyringInviteActions['begin']>[0] {
  const configuration = S3ConnectionFixture.configuration()
  return {
    keyringId: member.keyringId,
    label: member.keyringLabel,
    switchKeyring,
    cloud: {
      draft: s3_provider_draft(configuration),
      source: { kind: 's3', configuration },
    },
  }
}

test('a refused invitation URL leaves a retryable saved mount and changes route exactly once on Retry', async () => {
  const { actions, vault, persist, publish } = keyring()
  vault.translations = JSON.stringify(en)
  window.history.replaceState({}, '', '/setup?step=cloud')
  const navigation = vi
    .spyOn(window.history, 'pushState')
    .mockImplementationOnce(() => {
      throw new Error('Simulated browser history refusal')
    })
  await actions.begin(selectedMember())
  expect(vault.guidedKeyringInvite).toMatchObject({
    phase: 'failed',
    cloud: false,
    mountId: savedCloud.id,
    failure: en.cloud_inventory.invite_navigation_failed,
  })
  expect(window.location.search).toBe('?step=cloud')
  expect(publish).not.toHaveBeenCalled()
  expect(persist).toHaveBeenCalledOnce()
  await actions.retry()
  expect(vault.guidedKeyringInvite).toMatchObject({
    phase: 'ready',
    mountId: savedCloud.id,
  })
  expect(navigation).toHaveBeenCalledTimes(2)
  expect(publish).toHaveBeenCalledOnce()
  expect(persist).toHaveBeenCalledOnce()
})

test('the initial requested ceremony remains pending only while the real assertion runs, and dismissal leaves an explicit unlock', async () => {
  const { actions, vault, persist } = keyring()
  vi.spyOn(KeyringSwitch.prototype, 'select').mockImplementation(
    async ({ transition }) => {
      transition?.selected()
      vault.deviceProtectionStatus = DeviceProtectionStatus.Passkey
      return KeyringSwitchOutcome.Locked
    },
  )
  let dismiss: () => void = () => {
    throw new Error('Assertion did not start')
  }
  const assertion = new Promise<void>((resolve) => {
    dismiss = resolve
  })
  const unlock = vi
    .spyOn(DeviceProtectionActions.prototype, 'unlockDeviceProtection')
    .mockImplementation(async () => {
      await assertion
      return DeviceProtectionActionOutcome.PasskeyNotAllowed
    })
  const requested = actions.begin(selectedMember(true))
  expect(vault.guidedKeyringInvite).toMatchObject({ phase: 'opening' })
  await vi.waitFor(() =>
    expect(vault.guidedKeyringInvite).toMatchObject({
      phase: 'verifyingPasskey',
    }),
  )
  expect(unlock).toHaveBeenCalledOnce()
  dismiss()
  await requested
  expect(vault.guidedKeyringInvite).toMatchObject({ phase: 'unlock' })
  await actions.restore()
  expect(unlock).toHaveBeenCalledOnce()
  expect(persist).not.toHaveBeenCalled()
})

test('a rejected handoff never leaves the general access gate pending or clears someone else’s transition', async () => {
  const { actions, vault } = keyring()
  vi.spyOn(KeyringSwitch.prototype, 'select').mockRejectedValue(
    new Error('internal test diagnostics'),
  )
  for (const pending of [false, true]) {
    vault.keyringTransitionPending = pending
    await actions.begin(selectedMember(true))
    expect(vault.guidedKeyringInvite).toMatchObject({ phase: 'failed' })
    expect(vault.keyringTransitionPending).toBe(pending)
  }
})
