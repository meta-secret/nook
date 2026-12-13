import { ReceiverAccessSource } from '$lib/vault/state/session.svelte'
import { afterEach, beforeAll, expect, test, vi } from 'vitest'
import initNookWasm, {
  DeviceProtectionStatus,
  NookVaultManager,
  type NookSecretPage,
  type AuthProvidersSnapshot,
} from '$app-wasm'
import { ProviderSetupKinds } from '$lib/vault/provider-setup-kinds'
import { ProviderRowFixture } from '../provider-fixtures'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

beforeAll(async () => {
  await initNookWasm()
})

afterEach(() => vi.restoreAllMocks())

test('a granted vault uses its newly saved provider even while the UI still has the earlier provider list', async () => {
  const vault = VaultStateTestFixture.create()
  const manager = new NookVaultManager()
  const row = ProviderRowFixture.github(
    ProviderRowFixture.unscoped('keyring-provider'),
  )
  const saved: AuthProvidersSnapshot = {
    providers: [row],
    activeVaultStoreId: { state: 'unselected' },
  }
  vi.spyOn(manager, 'load_auth_providers_snapshot').mockResolvedValue(saved)
  const select = vi.spyOn(manager, 'identity_vault_provider')
  let refuse: (failure: Error) => void = () => {}
  const opening = new Promise<NookSecretPage>((_, reject) => {
    refuse = reject
  })
  vi.spyOn(manager, 'connect_identity_vault_by_row').mockReturnValue(opening)
  vault.openManager(manager)
  VaultStateTestFixture.runStorageImmediately(vault)

  const opened = vault.identityControl.openVault('store_latervault1')
  await vi.waitFor(() => {
    expect(manager.connect_identity_vault_by_row).toHaveBeenCalledOnce()
  })
  // The keyring's rows and Open read this: a second press cannot queue
  // another open while this one runs.
  expect(vault.providers).toEqual([])
  expect(select).toHaveBeenCalledWith(saved, 'store_latervault1')
  expect(manager.connect_identity_vault_by_row).toHaveBeenCalledWith(
    row,
    'store_latervault1',
    vault.secretPageSize,
  )
  expect(vault.identityControl.busy).toBe(true)

  refuse(new Error('the provider is unreachable'))
  expect((await opened).isErr()).toBe(true)
  expect(vault.identityControl.busy).toBe(false)
})

test('a missing saved provider fails before attempting to open the granted vault', async () => {
  const vault = VaultStateTestFixture.create()
  const manager = new NookVaultManager()
  vault.openManager(manager)
  VaultStateTestFixture.runStorageImmediately(vault)
  vi.spyOn(manager, 'load_auth_providers_snapshot').mockResolvedValue({
    providers: [],
    activeVaultStoreId: { state: 'unselected' },
  })
  const connect = vi.spyOn(manager, 'connect_identity_vault_by_row')
  const opened = await vault.identityControl.openVault('store_latervault1')
  expect(opened.isErr()).toBe(true)
  expect(connect).not.toHaveBeenCalled()
  expect(vault.identityControl.busy).toBe(false)
})

test('locking the receiver while a granted vault is loading releases the late page and keeps the vault locked', async () => {
  const vault = VaultStateTestFixture.create()
  const manager = new NookVaultManager()
  vault.openManager(manager)
  VaultStateTestFixture.runStorageImmediately(vault)
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  vault.receivedVaultAccess = {
    source: ReceiverAccessSource.Invitation,
    identityId: 'personal',
    cloud: ProviderSetupKinds.S3,
  }
  vi.spyOn(manager, 'identity_control_snapshot').mockResolvedValue({
    identityId: 'personal',
    identityLabel: 'Personal',
    standing: 'member',
    members: [],
    devices: [],
    deviceCount: 2,
    creation: { state: 'Unavailable' },
    extensionOnThisDevice: 'notJoined',
    joinRequests: [],
    mounts: [],
    recoveryPassphrases: [],
    vaults: [
      {
        storeId: 'work',
        grantedToCurrentInstallation: true,
        membersMissingDek: [],
      },
    ],
  })
  vi.spyOn(manager, 'load_auth_providers_snapshot').mockResolvedValue({
    providers: [],
    activeVaultStoreId: { state: 'unselected' },
  })
  vi.spyOn(manager, 'identity_vault_provider').mockReturnValue(
    ProviderRowFixture.s3(ProviderRowFixture.unscoped('bucket')),
  )
  let finish: (page: NookSecretPage) => void = () => {}
  const download = new Promise<NookSecretPage>((resolve) => {
    finish = resolve
  })
  const connect = vi
    .spyOn(manager, 'connect_identity_vault_by_row')
    .mockReturnValue(download)
  const apply = vi.spyOn(vault, 'applyConnectedSecretPage')
  const action = vault.identityControl.openVault('work')
  await vi.waitFor(() => expect(connect).toHaveBeenCalledOnce())
  vault.sessionEpoch += 1
  vault.deviceProtectionStatus = DeviceProtectionStatus.Passkey
  vault.receivedVaultAccess = false
  const release = vi.fn()
  finish({
    free: release,
    [Symbol.dispose]: release,
    take_items: () => [],
    limit: 10,
    offset: 0,
    total: 0,
  })
  expect((await action).isErr()).toBe(true)
  expect(release).toHaveBeenCalledOnce()
  expect(apply).not.toHaveBeenCalled()
  expect(vault.isAuthenticated).toBe(false)
})
