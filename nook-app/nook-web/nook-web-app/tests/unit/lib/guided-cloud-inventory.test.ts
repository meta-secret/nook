import { afterEach, beforeAll, expect, test, vi } from 'vitest'
import { ok, type Result } from 'neverthrow'
import { SerialOperationQueue } from '$lib/runtime/serial-operation-queue'
import initNookWasm, {
  DeviceProtectionStatus,
  NookVaultManager,
  s3_provider_draft,
  type CredentialCheckReport,
  type NookSecretPage,
  type ProviderDraft,
  type ProviderIdentityChoice,
} from '$app-wasm'
import { FirstRunActions, FirstRunInventoryKind } from '$lib/vault/first-run'
import { identityChoices } from '$lib/components/provider-vaults/identity-plan.svelte'
import { GuidedCloudInventory } from '$lib/vault/guided-cloud-inventory'
import { VaultOAuthActions } from '$lib/vault/oauth'
import {
  ProviderPersistenceActions,
  ProviderSaveOutcome,
} from '$lib/vault/provider-persistence.svelte'
import { ProviderDraftFixture } from '../provider-fixtures'
import { S3ConnectionFixture } from '../s3-connection-fixture'
import { summary } from '../provider-vault-summary-fixtures'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { RosterHydrationKind } from '$lib/vault/action-contexts'
import { ActiveVaultAuthSyncOutcome } from '$lib/vault/local-login'
import { VaultSessionUnlockOutcome } from '$lib/vault/session'
import { WorkspaceSection } from '$lib/vault/state/ui.svelte'

beforeAll(async () => {
  await initNookWasm()
})
afterEach(() => vi.restoreAllMocks())

function deferred<T>() {
  let resolve: (value: T) => void = () => {
    throw new Error('Deferred read was not initialized')
  }
  const promise = new Promise<T>((finish) => {
    resolve = finish
  })
  return { promise, resolve }
}

function setup(draft: ProviderDraft) {
  const vault = VaultStateTestFixture.create()
  const queue = new SerialOperationQueue()
  vault.enqueueStorage = (operation) => queue.enqueue(operation)
  vault.openActiveVault('store_original')
  vault.isAuthenticated = true
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  vault.stageProviderDraft(draft)
  const inventory = new GuidedCloudInventory(vault, vault.providerDraft)
  return { vault, inventory }
}

const remote = summary('store_familyvault', { state: 'granted' })
const listing = { identities: [], vaults: [remote] }

function remoteChoice(): ProviderIdentityChoice {
  const result = identityChoices({
    ...listing,
    checks: [],
    authenticated: true,
  })
  if (result.isErr() || !result.value[0])
    throw new Error('Expected a listed identity')
  return result.value[0]
}

test('a missing Drive root is a verified empty read and creates neither a folder nor a provider', async () => {
  const { vault, inventory } = setup(ProviderDraftFixture.googleDriveSignedIn())
  const read = vi
    .spyOn(VaultOAuthActions.prototype, 'listGoogleDriveVaults')
    .mockResolvedValue(ok({ root: 'absent' }))
  const connect = vi.spyOn(
    VaultOAuthActions.prototype,
    'connectGoogleVaultFolder',
  )
  expect(await inventory.read()).toEqual({
    kind: 'loaded',
    listing: { identities: [], vaults: [] },
  })
  expect(read).toHaveBeenCalledOnce()
  expect(connect).not.toHaveBeenCalled()
  expect(vault.providers).toEqual([])
  expect(vault.activeVault).toEqual({ kind: 'open', storeId: 'store_original' })
})

test('only signed-in iCloud without an addressed share offers its creation route', async () => {
  for (const draft of [
    ProviderDraftFixture.githubAwaitingToken(),
    ProviderDraftFixture.googleDriveAwaitingSignIn(),
  ]) {
    expect((await setup(draft).inventory.read()).kind).toBe('failed')
  }
  const { inventory } = setup(ProviderDraftFixture.icloudSignedIn())
  expect(await inventory.read()).toEqual({ kind: 'unaddressed' })
  expect(await inventory.createRepository()).toEqual({ kind: 'stale' })
})

test('an account change discards a pending listing and rejects every selection from it', async () => {
  const { inventory, vault } = setup(ProviderDraftFixture.googleDriveSignedIn())
  const pending = deferred<Awaited<ReturnType<FirstRunActions['listVaults']>>>()
  vi.spyOn(FirstRunActions.prototype, 'listVaults').mockReturnValue(
    pending.promise,
  )
  const previous = inventory.read()
  vault.stageProviderDraft(ProviderDraftFixture.githubEntered())
  pending.resolve({ kind: FirstRunInventoryKind.Loaded, listing })
  expect(await previous).toEqual({ kind: 'stale' })
  expect(inventory.canOpen(remote)).toBe(false)
  expect(await inventory.open(remote)).toEqual({ kind: 'stale' })
  expect(await inventory.act(remoteChoice(), 'askToJoin')).toEqual({
    kind: 'stale',
  })
  expect(vault.activeVault).toEqual({ kind: 'open', storeId: 'store_original' })
})

test.each(['refresh', 'close'])(
  'a delayed passkey check is discarded and cleared after %s',
  async (exit) => {
    const { inventory, vault } = setup(
      ProviderDraftFixture.googleDriveSignedIn(),
    )
    const manager = new NookVaultManager()
    vault.openManager(manager)
    vi.spyOn(FirstRunActions.prototype, 'listVaults').mockResolvedValue({
      kind: FirstRunInventoryKind.Loaded,
      listing,
    })
    const pending = deferred<CredentialCheckReport>()
    const check = vi
      .spyOn(manager, 'check_keyring_passkey')
      .mockReturnValue(pending.promise)
    const clear = vi
      .spyOn(manager, 'clear_keyring_passkey_check')
      .mockImplementation(() => {})
    await inventory.read()
    const action = inventory.check(remoteChoice())
    await vi.waitFor(() => expect(check).toHaveBeenCalledOnce())
    if (exit === 'close') inventory.close()
    else await inventory.read()
    expect(clear).not.toHaveBeenCalled()
    pending.resolve({ credential: { fingerprint: 'test' }, identities: [] })
    expect((await action).isErr()).toBe(true)
    await vi.waitFor(() => expect(clear).toHaveBeenCalledOnce())
  },
)

test('an admitted existing identity is saved beside the original without uploading the original vault', async () => {
  const configuration = S3ConnectionFixture.configuration()
  const { inventory, vault } = setup(s3_provider_draft(configuration))
  const read = vi
    .spyOn(FirstRunActions.prototype, 'listVaults')
    .mockResolvedValue({ kind: FirstRunInventoryKind.Loaded, listing })
  const manager = new NookVaultManager()
  vault.openManager(manager)
  vi.spyOn(manager, 'add_identity_with_passkey').mockResolvedValue({
    identityId: remote.identity.identityId,
    selection: 'besideIdentityInUse',
  })
  const save = vi
    .spyOn(ProviderPersistenceActions.prototype, 'saveProviderForAddedIdentity')
    .mockResolvedValue(ok(ProviderSaveOutcome.Saved))
  const draft = vault.providerDraft
  await inventory.read()
  expect(read).toHaveBeenCalledWith({ kind: 's3', configuration })
  const selected = await inventory.act(remoteChoice(), 'addToBrowser')
  expect(selected.kind).toBe('opened')
  expect(save).toHaveBeenCalledWith(
    remote.identity.identityId,
    expect.objectContaining({ draft }),
  )
  expect(vault.activeVault).toEqual({ kind: 'open', storeId: 'store_original' })
  expect(vault.providers).toEqual([])
  expect(vault.workspaceSection).toBe(WorkspaceSection.Identities)
})

test('remote Open requires access on the exact listed row and uses only the inspected provider', async () => {
  const configuration = S3ConnectionFixture.configuration()
  const { inventory, vault } = setup(s3_provider_draft(configuration))
  const locked = summary('store_locked', { state: 'locked' })
  vi.spyOn(FirstRunActions.prototype, 'listVaults').mockResolvedValue({
    kind: FirstRunInventoryKind.Loaded,
    listing: { identities: [], vaults: [remote, locked] },
  })
  const manager = new NookVaultManager()
  vault.openManager(manager)
  const opened = vi
    .spyOn(manager, 'open_listed_vault')
    .mockRejectedValue(new Error('signed vault access refused'))
  const other = vi.spyOn(manager, 'connect_identity_vault_by_row')
  await inventory.read()
  expect(inventory.canOpen({ ...locked, access: { state: 'granted' } })).toBe(
    false,
  )
  expect(inventory.canOpen(remote)).toBe(true)
  expect((await inventory.open(remote)).kind).toBe('failed')
  expect(opened).toHaveBeenCalledWith(
    { kind: 's3', configuration },
    remote.storeId,
    vault.secretPageSize,
  )
  expect(other).not.toHaveBeenCalled()
  expect(vault.activeVault).toEqual({ kind: 'open', storeId: 'store_original' })
  expect(vault.providers).toEqual([])
})

test.each(['catalog expanded', 'account changed', 'history moved'])(
  'a committed remote open retains its actual page when the %s',
  async (transition) => {
    const { inventory, vault } = setup(
      s3_provider_draft(S3ConnectionFixture.configuration()),
    )
    window.history.replaceState({}, '', '/app/setup?step=cloud')
    vault.workspaceSection = WorkspaceSection.Setup
    vi.spyOn(FirstRunActions.prototype, 'listVaults').mockResolvedValue({
      kind: FirstRunInventoryKind.Loaded,
      listing,
    })
    await inventory.read()
    const manager = new NookVaultManager()
    vault.openManager(manager)
    const download = deferred<NookSecretPage>()
    const connect = vi
      .spyOn(manager, 'open_listed_vault')
      .mockReturnValue(download.promise)
    const apply = vi.spyOn(vault, 'applyConnectedSecretPage')
    vi.spyOn(vault, 'refreshLocalVaultCatalog').mockImplementation(async () => {
      vault.openActiveVault(remote.storeId)
      inventory.close()
      return ok(vault.localVaultCatalog)
    })
    vi.spyOn(vault, 'syncActiveVaultStoreIdToAuth').mockResolvedValue(
      ok(ActiveVaultAuthSyncOutcome.Synchronized),
    )
    vi.spyOn(vault, 'hydrateMultiDeviceState').mockResolvedValue(
      ok({
        kind: RosterHydrationKind.Hydrated,
        pendingJoinCount: 0,
        vaultMemberCount: 1,
      }),
    )
    vi.spyOn(vault, 'markVaultUnlocked').mockReturnValue(
      ok(VaultSessionUnlockOutcome.Unlocked),
    )
    vi.spyOn(vault, 'startIdleSessionTracking').mockImplementation(() => {})
    vi.spyOn(vault, 'startVaultSync').mockImplementation(() => {})
    const action = inventory.open(remote)
    await vi.waitFor(() => expect(connect).toHaveBeenCalledOnce())
    if (transition === 'account changed') {
      vault.stageProviderDraft(ProviderDraftFixture.githubEntered())
      inventory.close()
    }
    if (transition === 'history moved')
      window.history.replaceState({}, '', '/app/setup')
    const free = vi.fn()
    download.resolve({
      free,
      [Symbol.dispose]: free,
      take_items: () => [],
      limit: 10,
      offset: 0,
      total: 0,
    })
    const opened = await action
    expect(apply).toHaveBeenCalledOnce()
    expect(free).toHaveBeenCalledOnce()
    expect(vault.activeVault).toEqual({ kind: 'open', storeId: remote.storeId })
    expect(vault.markVaultUnlocked).toHaveBeenCalledOnce()
    if (transition === 'account changed') {
      expect(opened.kind).toBe('stale')
      expect(vault.providerDraft.type).toBe('github')
      expect(vault.workspaceSection).toBe(WorkspaceSection.Setup)
    } else if (transition === 'history moved') {
      expect(opened.kind).toBe('stale')
      expect(window.location.search).toBe('')
      expect(vault.workspaceSection).toBe(WorkspaceSection.Setup)
    } else {
      expect(opened.kind).toBe('opened')
      expect(vault.workspaceSection).toBe(WorkspaceSection.Vault)
    }
  },
)

test('leaving a queued identity choice never starts a passkey or sends a join request for its old location', async () => {
  const { inventory, vault } = setup(ProviderDraftFixture.googleDriveSignedIn())
  vi.spyOn(FirstRunActions.prototype, 'listVaults').mockResolvedValue({
    kind: FirstRunInventoryKind.Loaded,
    listing,
  })
  await inventory.read()
  const manager = new NookVaultManager()
  vault.openManager(manager)
  const add = vi.spyOn(manager, 'add_identity_with_passkey')
  const ask = vi.spyOn(manager, 'request_identity_join')
  const queued = deferred<Result<boolean, never>>()
  const first = vault.enqueueStorage(() => queued.promise)
  const second = inventory.act(remoteChoice(), 'addToBrowser')
  inventory.close()
  queued.resolve(ok(true))
  await first
  expect(await second).toEqual({ kind: 'stale' })
  expect(add).not.toHaveBeenCalled()
  expect(ask).not.toHaveBeenCalled()
})
