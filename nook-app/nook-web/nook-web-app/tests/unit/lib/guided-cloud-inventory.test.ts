import { GuidedInventoryKind } from '$lib/vault/guided-cloud-inventory'
import { afterEach, beforeAll, expect, test, vi } from 'vitest'
import { err, ok, type Result } from 'neverthrow'
import {
  VaultStorageFailure,
  VaultStorageFailureKind,
} from '$lib/runtime/storage-failure'
import { SerialOperationQueue } from '$lib/runtime/serial-operation-queue'
import initNookWasm, {
  DeviceProtectionStatus,
  NookVaultManager,
  s3_provider_draft,
  type CredentialCheckReport,
  type ProviderDraft,
  type ProviderIdentityChoice,
} from '$app-wasm'
import { FirstRunActions, FirstRunInventoryKind } from '$lib/vault/first-run'
import { identityChoices } from '$lib/components/provider-vaults/identity-plan.svelte'
import { GuidedCloudInventory } from '$lib/vault/guided-cloud-inventory'
import { IdentityPlanActions } from '$lib/vault/identity-plan-actions'
import { AccessCheckActions } from '$lib/vault/access-check'
import en from '../../../../../nook-platform/nook-app-common/locales/en.json' with { type: 'json' }
import { VaultOAuthActions } from '$lib/vault/oauth'
import {
  ProviderPersistenceActions,
  ProviderSaveOutcome,
} from '$lib/vault/provider-persistence.svelte'
import { ProviderDraftFixture } from '../provider-fixtures'
import { S3ConnectionFixture } from '../s3-connection-fixture'
import { GuidedKeyringInviteActions } from '$lib/vault/guided-keyring-invite'
import { joinedSummary, summary } from '../provider-vault-summary-fixtures'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { FirstRunStage, WorkspaceSection } from '$lib/vault/state/ui.svelte'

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
  const source: ConstructorParameters<typeof GuidedCloudInventory>[0] = {
    vault,
    draft: vault.providerDraft,
  }
  const inventory = new GuidedCloudInventory(source)
  return { vault, inventory }
}

const remote = summary('store_familyvault', { state: 'granted' })
const listing = { identities: [], vaults: [remote] }

function planned(
  decision: Parameters<GuidedCloudInventory['act']>[0]['decision'],
): Parameters<GuidedCloudInventory['act']>[0] {
  return { choice: remoteChoice(), decision }
}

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
    kind: GuidedInventoryKind.Loaded,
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
  expect(await inventory.read()).toEqual({
    kind: GuidedInventoryKind.Unaddressed,
  })
  expect(await inventory.createRepository()).toEqual({
    kind: GuidedInventoryKind.Stale,
  })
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
  expect(await previous).toEqual({ kind: GuidedInventoryKind.Stale })
  expect(await inventory.act(planned('askToJoin'))).toEqual({
    kind: GuidedInventoryKind.Stale,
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
    expect(inventory.isClosed).toBe(exit === 'close')
    expect(clear).not.toHaveBeenCalled()
    pending.resolve({ credential: { fingerprint: 'test' }, identities: [] })
    expect((await action).isErr()).toBe(true)
    await vi.waitFor(() => expect(clear).toHaveBeenCalledOnce())
  },
)

test('retry after admission saves only the selected cloud beside the original without re-registering its key', async () => {
  const configuration = S3ConnectionFixture.configuration()
  const { inventory, vault } = setup(s3_provider_draft(configuration))
  const read = vi
    .spyOn(FirstRunActions.prototype, 'listVaults')
    .mockResolvedValue({ kind: FirstRunInventoryKind.Loaded, listing })
  const manager = new NookVaultManager()
  vault.openManager(manager)
  const admit = vi
    .spyOn(manager, 'add_identity_with_passkey')
    .mockResolvedValue({
      identityId: remote.identity.identityId,
      selection: 'besideIdentityInUse',
    })
  const save = vi
    .spyOn(ProviderPersistenceActions.prototype, 'saveProviderForAddedIdentity')
    .mockResolvedValueOnce(
      err(new VaultStorageFailure(VaultStorageFailureKind.OperationFailed)),
    )
    .mockResolvedValue(ok(ProviderSaveOutcome.Saved))
  const draft = vault.providerDraft
  await inventory.read()
  expect(read).toHaveBeenCalledWith({ kind: 's3', configuration })
  const selected = await inventory.act(planned('addToBrowser'))
  expect(selected.kind).toBe('connectionFailed')
  expect(vault.errorMsg).toBe('')
  expect(await inventory.act(planned('addToBrowser'))).toEqual({
    kind: GuidedInventoryKind.Stale,
  })
  expect(await inventory.retryConnection()).toEqual({
    kind: GuidedInventoryKind.Connected,
  })
  expect(admit).toHaveBeenCalledOnce()
  expect(save).toHaveBeenCalledTimes(2)
  const expectedSave = {
    identityId: remote.identity.identityId,
    selection: { draft, existing: false },
  }
  expect(save.mock.calls).toMatchObject([[expectedSave], [expectedSave]])
  expect(vault.activeVault).toEqual({ kind: 'open', storeId: 'store_original' })
  expect(vault.providers).toEqual([])
  expect(vault.workspaceSection).toBe(WorkspaceSection.Identities)
})

test.each(['account', 'session', 'exit'])(
  'a pending provider write cannot cross a change of %s',
  async (change) => {
    const { vault, inventory } = setup(
      s3_provider_draft(S3ConnectionFixture.configuration()),
    )
    vi.spyOn(FirstRunActions.prototype, 'listVaults').mockResolvedValue({
      kind: FirstRunInventoryKind.Loaded,
      listing,
    })
    const save = vi
      .spyOn(
        ProviderPersistenceActions.prototype,
        'saveProviderForAddedIdentity',
      )
      .mockResolvedValue(
        err(new VaultStorageFailure(VaultStorageFailureKind.OperationFailed)),
      )
    await inventory.read()
    expect(
      (await inventory.connectAdmitted(remote.identity.identityId)).kind,
    ).toBe('connectionFailed')
    if (change === 'account')
      vault.stageProviderDraft(ProviderDraftFixture.githubEntered())
    if (change === 'session') vault.sessionEpoch++
    if (change === 'exit') inventory.close()
    expect(await inventory.retryConnection()).toEqual({
      kind: GuidedInventoryKind.Stale,
    })
    expect(save).toHaveBeenCalledOnce()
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
  const second = inventory.act(planned('addToBrowser'))
  inventory.close()
  queued.resolve(ok(true))
  await first
  expect(await second).toEqual({ kind: GuidedInventoryKind.Stale })
  expect(add).not.toHaveBeenCalled()
  expect(ask).not.toHaveBeenCalled()
})

test('Use rechecks the native listing before accepting a displayed member action', async () => {
  const { inventory, vault } = setup(ProviderDraftFixture.googleDriveSignedIn())
  vi.spyOn(FirstRunActions.prototype, 'listVaults').mockResolvedValue({
    kind: FirstRunInventoryKind.Loaded,
    listing,
  })
  await inventory.read()
  const staleMember: ProviderIdentityChoice = {
    ...remoteChoice(),
    standing: { kind: 'thisBrowser' },
    setup: { kind: 'inUse' },
  }
  expect(await inventory.use(staleMember)).toEqual({
    kind: GuidedInventoryKind.Stale,
  })
  expect(vault.guidedKeyringInvite).toBe(false)
  expect(vault.activeVault).toEqual({ kind: 'open', storeId: 'store_original' })
})

test('rejected native admission releases the selected row for a fresh attempt and hides native exception text', async () => {
  const { inventory, vault } = setup(ProviderDraftFixture.googleDriveSignedIn())
  vault.translations = JSON.stringify(en)
  vi.spyOn(FirstRunActions.prototype, 'listVaults').mockResolvedValue({
    kind: FirstRunInventoryKind.Loaded,
    listing,
  })
  const plan = vi
    .spyOn(IdentityPlanActions.prototype, 'run')
    .mockRejectedValue(new Error('private diagnostic'))
  await inventory.read()
  const choice = remoteChoice()
  vi.spyOn(AccessCheckActions.prototype, 'checkKeyring').mockResolvedValue(
    ok({
      credential: { fingerprint: 'test' },
      identities: [
        {
          identityId: choice.identity.identityId,
          words: choice.identity.words,
          name: choice.identity.name,
          outcome: 'opens',
          vaults: [],
        },
      ],
    }),
  )
  await inventory.check(choice)
  const failure = {
    kind: GuidedInventoryKind.Failed,
    failure: en.extension.companion.use_identity_failed,
  }
  expect(await inventory.use(choice)).toEqual(failure)
  expect(await inventory.use(choice)).toEqual(failure)
  expect(plan).toHaveBeenCalledTimes(2)
  expect(vault.guidedKeyringInvite).toBe(false)
})

function freshDiscovery() {
  const vault = VaultStateTestFixture.create()
  const manager = new NookVaultManager()
  vault.openManager(manager)
  VaultStateTestFixture.runStorageImmediately(vault)
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  vault.firstRun = FirstRunStage.Discover
  vault.stageProviderDraft(
    s3_provider_draft(S3ConnectionFixture.configuration()),
  )
  const source: ConstructorParameters<typeof GuidedCloudInventory>[0] = {
    vault,
    draft: vault.providerDraft,
  }
  const inventory = new GuidedCloudInventory(source)
  const handoff = vi
    .spyOn(GuidedKeyringInviteActions.prototype, 'begin')
    .mockResolvedValue()
  const create = vi.spyOn(vault, 'createLocalVaultWithDeviceKeys')
  const alternate = vi.spyOn(manager, 'add_identity_with_passkey_in_use')
  return { vault, manager, inventory, handoff, create, alternate }
}

test.each(['member', 'approved'])(
  'fresh %s adopts the listed keyring directly into invite setup',
  async (standing) => {
    const { vault, manager, inventory, handoff, create, alternate } =
      freshDiscovery()
    const listed = joinedSummary('idn_sharedvault', 'approved')
    if (standing === 'member' && listed.identity.log.state === 'read')
      listed.identity.log.thisBrowser = true
    const found = { identities: [], vaults: [listed] }
    vi.spyOn(FirstRunActions.prototype, 'listVaults').mockResolvedValue({
      kind: FirstRunInventoryKind.Loaded,
      listing: found,
    })
    const finish = vi
      .spyOn(manager, 'complete_identity_join')
      .mockResolvedValue({ state: 'approved' })
    await inventory.read()
    expect(inventory.identityInUse).toBe(false)
    const choices = identityChoices({
      ...found,
      checks: [],
      authenticated: inventory.identityInUse,
    })
    if (choices.isErr() || !choices.value[0]) throw new Error('Expected member')
    expect(await inventory.use(choices.value[0])).toEqual({
      kind: GuidedInventoryKind.Connected,
    })
    expect(finish).toHaveBeenCalledOnce()
    expect(handoff).toHaveBeenCalledWith(
      expect.objectContaining({
        identityId: listed.identity.identityId,
        switchIdentity: false,
      }),
    )
    expect(vault.firstRun).toBe(FirstRunStage.Off)
    expect(create).not.toHaveBeenCalled()
    expect(alternate).not.toHaveBeenCalled()
  },
)

test('fresh discovery requests membership with its protected key, then waits without creating a second identity', async () => {
  const { vault, manager, inventory, handoff, create, alternate } =
    freshDiscovery()
  vi.spyOn(FirstRunActions.prototype, 'listVaults').mockResolvedValue({
    kind: FirstRunInventoryKind.Loaded,
    listing,
  })
  vi.spyOn(manager, 'begin_identity_join').mockResolvedValue('current-key')
  const ask = vi.spyOn(manager, 'request_identity_join').mockResolvedValue({
    identityId: remote.identity.identityId,
    appId: 'app_fresh',
    requestedAt: '2026-10-28T08:00:00Z',
  })
  const check = vi.spyOn(manager, 'check_keyring_passkey')
  await inventory.read()
  expect((await inventory.check(remoteChoice())).isErr()).toBe(true)
  expect(check).not.toHaveBeenCalled()
  expect(await inventory.act(planned('addWithPasskeyInUse'))).toEqual({
    kind: GuidedInventoryKind.Stale,
  })
  expect(await inventory.act(planned('askToJoin'))).toEqual({
    kind: GuidedInventoryKind.Refresh,
  })
  expect(ask).toHaveBeenCalledOnce()
  expect(vault.firstRun).toBe(FirstRunStage.Discover)
  expect(handoff).not.toHaveBeenCalled()
  expect(create).not.toHaveBeenCalled()
  expect(alternate).not.toHaveBeenCalled()
})
