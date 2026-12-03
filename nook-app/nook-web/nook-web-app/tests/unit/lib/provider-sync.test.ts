import { err, ok, type Result } from 'neverthrow'
import * as wasmModule from '$app-wasm'
import {
  NookVaultManager,
  NookVaultSyncAccessState,
  ProviderSyncFailureHandling,
  ProviderSyncVisibility,
  ProviderSyncFreshness,
  JoinEnrollmentState,
  VaultStorageSyncDecision,
  type NookVaultSyncResult,
} from '$app-wasm'
import { scopedProviderVault, type StorageProvider } from '$lib/auth/providers'
import { ProviderRowFixture } from '../provider-fixtures'
import { VaultStorageSynchronization } from '$lib/nook'
import {
  VaultStorageFailure,
  VaultStorageFailureKind,
} from '$lib/runtime/storage-failure'
import {
  ProviderSyncActions,
  ProviderSyncOutcome,
} from '$lib/vault/provider-sync.svelte'
import {
  ProviderSyncMetadataUpdateOutcome,
  VaultSyncActions,
} from '$lib/vault/sync.svelte'
import type { VaultState } from '$lib/vault.svelte'
import { afterEach, describe, expect, test, vi } from 'vitest'
import { VaultAccessStatus } from '$lib/nook'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import {
  InitialProviderConnection,
  RosterHydrationKind,
  VaultSyncApplicationKind,
} from '$lib/vault/action-contexts'

type ProviderSyncScenario = {
  readonly manager: NookVaultManager
  readonly state: VaultState
  readonly secretRefresh: ReturnType<typeof vi.fn>
  readonly syncResult: NookVaultSyncResult
}

const ownedScenarios: ProviderSyncScenario[] = []

function githubProvider(): StorageProvider {
  return {
    ...ProviderRowFixture.github({
      id: 'joiner-provider',
      storeId: scopedProviderVault('joiner-store'),
    }),
    label: 'Joiner GitHub',
  }
}

function approvedSyncResult(): NookVaultSyncResult {
  return {
    accessState: NookVaultSyncAccessState.Assessed,
    accessStatus: VaultAccessStatus.Ready,
    changed: true,
    pendingJoins: [],
    secrets: [],
    vaultMembers: [],
    free: vi.fn(),
    [Symbol.dispose]: vi.fn(),
  }
}

function providerSyncScenario(authenticated: boolean): ProviderSyncScenario {
  vi.spyOn(wasmModule, 'read_local_vault_yaml').mockResolvedValue('vault-yaml')
  const manager = new NookVaultManager()
  const state = VaultStateTestFixture.create()
  const syncResult = approvedSyncResult()
  const secretRefresh = vi.fn(async () =>
    authenticated
      ? ok({
          displayedSecretCount: 0,
          totalSecretCount: 0,
          pageOffset: 0,
          query: '',
        })
      : err(new VaultStorageFailure(VaultStorageFailureKind.OperationFailed)),
  )

  state.openManager(manager)
  state.providers = [githubProvider()]
  state.isAuthenticated = authenticated
  const immediateStorage = async <Value, Failure = VaultStorageFailure>(
    operation: () => Result<Value, Failure> | Promise<Result<Value, Failure>>,
  ): Promise<Result<Value, Failure>> => operation()
  state.enqueueStorage = immediateStorage
  state.applyVaultSyncResult = vi.fn<VaultState['applyVaultSyncResult']>(
    (result) => {
      result.free()
      return ok({ kind: VaultSyncApplicationKind.AuthenticatedRosterApplied })
    },
  )
  state.refreshSecretsFromSession = secretRefresh
  state.refreshReplacementConflicts = vi.fn(async () =>
    ok({ replacementConflictCount: 0, securityConflictCount: 0 }),
  )
  state.updateProviderSyncMetadata = vi.fn(async () =>
    ok(ProviderSyncMetadataUpdateOutcome.Updated),
  )
  state.hydrateMultiDeviceState = vi.fn<VaultState['hydrateMultiDeviceState']>(
    async () => ok({ kind: RosterHydrationKind.Skipped }),
  )
  vi.spyOn(VaultStorageSynchronization.prototype, 'run').mockResolvedValue(
    ok(syncResult),
  )
  ownedScenarios.push({ manager, state, secretRefresh, syncResult })
  return { manager, state, secretRefresh, syncResult }
}

afterEach(() => {
  for (const scenario of ownedScenarios) {
    scenario.state.clearManager()
    scenario.manager.free()
  }
  ownedScenarios.length = 0
  vi.restoreAllMocks()
  vi.useRealTimers()
})

describe('provider synchronization', () => {
  test('keeps the pending join open after unauthenticated storage sync without reading secrets', async () => {
    const scenario = providerSyncScenario(false)
    scenario.state.openActiveVault('joiner-store')
    scenario.state.joinEnrollmentPrompt = JoinEnrollmentState.Pending
    scenario.state.awaitingJoinApproval = true
    scenario.state.applyVaultSyncResult = vi.fn<
      VaultState['applyVaultSyncResult']
    >((result) => {
      result.free()
      return ok({ kind: VaultSyncApplicationKind.JoinApprovalMarkedPending })
    })
    const storageSyncRequest: Parameters<
      VaultSyncActions['syncFromStorage']
    >[0] = {
      freshness: ProviderSyncFreshness.Scheduled,
    }
    const synchronized = await new VaultSyncActions(
      scenario.state,
    ).syncFromStorage(storageSyncRequest)

    expect(synchronized).toEqual(ok(ProviderSyncOutcome.Synced))
    expect(VaultStorageSynchronization.prototype.run).toHaveBeenCalledOnce()
    expect(scenario.secretRefresh).not.toHaveBeenCalled()
    expect(scenario.state.joinEnrollmentPrompt).toBe(
      JoinEnrollmentState.Pending,
    )
    expect(scenario.state.awaitingJoinApproval).toBe(true)
    expect(scenario.state.isAuthenticated).toBe(false)
    expect(scenario.state.errorMsg).toBe('')
    expect(scenario.state.isSyncing).toBe(false)
  })

  test('preserves a provider failure while the join remains unauthenticated', async () => {
    const scenario = providerSyncScenario(false)
    scenario.state.openActiveVault('joiner-store')
    scenario.state.joinEnrollmentPrompt = JoinEnrollmentState.Pending
    const failure = new VaultStorageFailure(
      VaultStorageFailureKind.OperationFailed,
    )
    vi.spyOn(VaultStorageSynchronization.prototype, 'run').mockResolvedValue(
      err(failure),
    )

    const storageSyncRequest: Parameters<
      VaultSyncActions['syncFromStorage']
    >[0] = {
      freshness: ProviderSyncFreshness.Scheduled,
    }
    const synchronized = await new VaultSyncActions(
      scenario.state,
    ).syncFromStorage(storageSyncRequest)

    expect(synchronized).toEqual(err(failure))
    expect(scenario.secretRefresh).not.toHaveBeenCalled()
    expect(scenario.state.joinEnrollmentPrompt).toBe(
      JoinEnrollmentState.Pending,
    )
    expect(scenario.state.isSyncing).toBe(false)
  })

  test('refreshes authenticated secrets after configured storage synchronization', async () => {
    const scenario = providerSyncScenario(true)
    vi.spyOn(
      scenario.state.clientPolicy,
      'vault_storage_sync_decision',
    ).mockReturnValue(VaultStorageSyncDecision.SyncConfiguredStorage)

    const storageSyncRequest: Parameters<
      VaultSyncActions['syncFromStorage']
    >[0] = {
      freshness: ProviderSyncFreshness.Forced,
    }
    const synchronized = await new VaultSyncActions(
      scenario.state,
    ).syncFromStorage(storageSyncRequest)

    expect(synchronized).toEqual(ok(ProviderSyncOutcome.Synced))
    expect(scenario.secretRefresh).toHaveBeenCalledOnce()
    expect(scenario.state.isSyncing).toBe(false)
  })

  test('completes an approved unauthenticated join without hydrating locked secrets', async () => {
    const scenario = providerSyncScenario(false)

    const synchronized = await new ProviderSyncActions(
      scenario.state,
    ).syncProviderById({
      providerId: 'joiner-provider',
      visibility: ProviderSyncVisibility.Quiet,
      failureHandling: ProviderSyncFailureHandling.Capture,
    })
    expect(synchronized).toEqual(ok(ProviderSyncOutcome.Synced))
    expect(scenario.secretRefresh).not.toHaveBeenCalled()
    expect(scenario.state.hydrateMultiDeviceState).not.toHaveBeenCalled()
  })

  test('a scheduled pull after a failed first upload cannot complete setup', async () => {
    const { state } = providerSyncScenario(true)
    state.openActiveVault('joiner-store')
    vi.spyOn(state, 'syncProviders', 'get').mockReturnValue(state.providers)
    vi.spyOn(state.clientPolicy, 'should_sync_from_providers').mockReturnValue(
      true,
    )
    vi.spyOn(
      VaultSyncActions.prototype,
      'hydrateMultiDeviceState',
    ).mockResolvedValue(ok({ kind: RosterHydrationKind.Skipped }))
    const mark = vi.spyOn(state, 'markSynced')
    const synchronized = await new VaultSyncActions(
      state,
    ).syncFromSyncProviders({
      visibility: ProviderSyncVisibility.Quiet,
      freshness: ProviderSyncFreshness.Scheduled,
    })
    expect(VaultStorageSynchronization.prototype.run).toHaveBeenCalledOnce()
    expect(synchronized).toEqual(ok(ProviderSyncOutcome.Skipped))
    expect(mark).not.toHaveBeenCalled()
    expect(state.updateProviderSyncMetadata).not.toHaveBeenCalled()
  })

  test('manual sync resumes a saved but unpublished mount without creating another', async () => {
    const { state } = providerSyncScenario(true)
    state.openActiveVault('joiner-store')
    vi.spyOn(state, 'syncProviders', 'get').mockReturnValue(state.providers)
    const retry = vi
      .spyOn(state, 'connectAndSyncStagedProvider')
      .mockImplementation(async (attempt) => {
        if (!attempt) throw new Error('Missing first sync')
        expect(attempt.saved).toBe(true)
        expect(attempt.mountId).toBe('joiner-provider')
        expect(attempt.current()).toBe(true)
        attempt.complete = true
      })
    const result = await state.syncProviderById({
      providerId: 'joiner-provider',
      visibility: ProviderSyncVisibility.Visible,
      failureHandling: ProviderSyncFailureHandling.Capture,
    })
    expect(result).toEqual(ok(ProviderSyncOutcome.Synced))
    expect(retry).toHaveBeenCalledOnce()
    expect(VaultStorageSynchronization.prototype.run).not.toHaveBeenCalled()
  })

  test.each([
    ProviderSyncOutcome.Synced,
    ProviderSyncOutcome.Skipped,
    ProviderSyncOutcome.FailureCaptured,
  ])(
    'manual refresh only advances last sync after a completed sync (%s)',
    async (outcome) => {
      const { state } = providerSyncScenario(true)
      state.openActiveVault('joiner-store')
      vi.spyOn(state, 'syncProviders', 'get').mockReturnValue(state.providers)
      vi.spyOn(state, 'initDeviceIdentity').mockResolvedValue(
        ok({ deviceId: 'device', devicePublicKey: 'fixture' }),
      )
      vi.spyOn(state, 'syncProviderById').mockResolvedValue(ok(outcome))
      const mark = vi.spyOn(state, 'markSynced')
      expect(await state.manualSync()).toEqual(ok(outcome))
      expect(mark).toHaveBeenCalledTimes(
        outcome === ProviderSyncOutcome.Synced ? 1 : 0,
      )
    },
  )

  test('a failed roster refresh leaves the first checkpoint unset', async () => {
    const { state } = providerSyncScenario(true)
    const failure = new VaultStorageFailure(
      VaultStorageFailureKind.OperationFailed,
    )
    vi.spyOn(state, 'hydrateMultiDeviceState').mockResolvedValue(err(failure))
    const synchronized = await state.syncProviderById({
      providerId: 'joiner-provider',
      initialConnection: InitialProviderConnection.Published,
      visibility: ProviderSyncVisibility.Quiet,
      failureHandling: ProviderSyncFailureHandling.Propagate,
    })
    expect(synchronized).toEqual(err(failure))
    expect(state.updateProviderSyncMetadata).not.toHaveBeenCalled()
  })

  test.each([
    InitialProviderConnection.Published,
    InitialProviderConnection.Import,
  ])(
    'hydrates secrets and records the first %s checkpoint',
    async (initialConnection) => {
      const scenario = providerSyncScenario(true)

      const synchronized = await new ProviderSyncActions(
        scenario.state,
      ).syncProviderById({
        initialConnection,
        providerId: 'joiner-provider',
        visibility: ProviderSyncVisibility.Quiet,
        failureHandling: ProviderSyncFailureHandling.Capture,
      })

      expect(synchronized).toEqual(ok(ProviderSyncOutcome.Synced))
      expect(scenario.secretRefresh).toHaveBeenCalledOnce()
      expect(scenario.state.hydrateMultiDeviceState).toHaveBeenCalledOnce()
      expect(scenario.state.updateProviderSyncMetadata).toHaveBeenCalledOnce()
    },
  )
})
