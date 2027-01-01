import { NookFailureFixture } from '../nook-failure-fixture'
import { ProviderRosterRound } from '$lib/vault/provider-roster-round.svelte'
import { err, ok, type Result } from 'neverthrow'
import * as wasmModule from '$app-wasm'
import {
  DeviceProtectionStatus,
  NookVaultManager,
  NookVaultSyncAccessState,
  ProviderSyncFailureHandling,
  ProviderSyncVisibility,
  ProviderSyncFreshness,
  JoinEnrollmentState,
  VaultStorageSyncDecision,
  type NookVaultSyncResult,
  type NookFailure,
} from '$app-wasm'
import { scopedProviderVault, type StorageProvider } from '$lib/auth/providers'
import { ProviderRowFixture } from '../provider-fixtures'
import { VaultStorageSynchronization } from '$lib/nook'
import {
  NativeVaultStorageFailure,
  VaultStorageFailure,
} from '$lib/runtime/storage-failure'
import {
  ProviderSyncActions,
  ProviderSyncOutcome,
} from '$lib/vault/provider-sync.svelte'
import {
  ProviderSyncMetadataUpdateOutcome,
  VaultSyncActions,
} from '$lib/vault/sync.svelte'
import { VaultSyncTick, VaultSyncTrigger } from '$lib/vault/sync-schedule'
import { EventOutboxRequestKind } from '$lib/vault/sync-operation-state'
import { KeyringActionOutcome } from '$lib/vault/keyring-control.svelte'
import { VaultState } from '$lib/vault.svelte'
import { afterEach, describe, expect, test, vi } from 'vitest'
import { VaultAccessStatus } from '$lib/nook'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import {
  EventOutboxFlushKind,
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

enum RemoteChange {
  Changed = 'changed',
  Unchanged = 'unchanged',
}

function approvedSyncResult(
  change = RemoteChange.Changed,
): NookVaultSyncResult {
  return {
    accessState: NookVaultSyncAccessState.Assessed,
    accessStatus: VaultAccessStatus.Ready,
    changed: change === RemoteChange.Changed,
    pendingJoins: [],
    secrets: [],
    vaultMembers: [],
    free: vi.fn(),
    [Symbol.dispose]: vi.fn(),
  }
}

function providerSyncScenario(authenticated: boolean): ProviderSyncScenario {
  // The WASM reader returns an empty string when no local snapshot is stored.
  vi.spyOn(wasmModule, 'read_local_vault_yaml').mockResolvedValue('')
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
      : err(new NativeVaultStorageFailure(new Error('provider unavailable'))),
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
    scenario.state.stopScheduledSync()
    scenario.state.clearManager()
    scenario.manager.free()
  }
  ownedScenarios.length = 0
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  vi.useRealTimers()
})

function providerRound() {
  const { manager, state } = providerSyncScenario(true)
  state.openActiveVault('joiner-store')
  const github = githubProvider()
  const driveRequest: Parameters<typeof ProviderRowFixture.googleDrive>[0] = {
    id: 'drive',
    storeId: github.storeId,
  }
  state.providers = [github, ProviderRowFixture.googleDrive(driveRequest)].map(
    (provider): StorageProvider => ({
      ...provider,
      syncCheckpoint: {
        state: 'synced',
        version: { state: 'version', version: 1 },
        synced_at: '2026-01-01T00:00:00.000Z',
        revision: { state: 'unknown' },
        common_content_hash: 'fixture',
      },
    }),
  )
  vi.spyOn(state, 'syncProviders', 'get').mockImplementation(
    () => state.providers,
  )
  vi.spyOn(state, 'initDeviceIdentity').mockResolvedValue(
    ok({ deviceId: 'device', devicePublicKey: 'fixture' }),
  )
  state.hydrateMultiDeviceState =
    VaultState.prototype.hydrateMultiDeviceState.bind(state)
  const follow = vi
    .spyOn(state.keyringControl, 'followOpenVault')
    .mockResolvedValue(ok(KeyringActionOutcome.Completed))
  const eventLog = vi.spyOn(manager, 'event_log_mode').mockReturnValue(true)
  const merge = vi
    .spyOn(manager, 'merge_remote_joins_from_provider')
    .mockResolvedValue([])
  const hydrate = vi
    .spyOn(manager, 'ensure_vault_roster_hydrated_js')
    .mockResolvedValue(true)
  vi.spyOn(manager, 'list_pending_joins').mockReturnValue([])
  vi.spyOn(manager, 'list_vault_members').mockReturnValue([])
  return { manager, state, follow, eventLog, merge, hydrate }
}

function publishedDrive() {
  const fixture = providerRound()
  const { state } = fixture
  const drive = ProviderRowFixture.googleDrive({
    id: 'drive',
    storeId: scopedProviderVault('joiner-store'),
  })
  state.providers = [drive]
  const publish = () =>
    state.syncProviderById({
      providerId: drive.id,
      initialConnection: InitialProviderConnection.Published,
      visibility: ProviderSyncVisibility.Quiet,
      failureHandling: ProviderSyncFailureHandling.Propagate,
    })
  return { ...fixture, publish }
}

function wakeRound() {
  const fixture = providerRound()
  const { manager, state } = fixture
  const [first] = state.providers
  if (!first) throw new Error('Missing S3 mount')
  const mount: Parameters<typeof ProviderRowFixture.s3>[0] = {
    id: 'object-store',
    storeId: first.storeId,
  }
  state.providers = [
    { ...ProviderRowFixture.s3(mount), syncCheckpoint: first.syncCheckpoint },
  ]
  const hint = vi
    .spyOn(manager, 'should_sync_vault_on_wake')
    .mockResolvedValue(false)
  const request: Parameters<VaultState['syncFromSyncProviders']>[0] = {
    visibility: ProviderSyncVisibility.Quiet,
    freshness: ProviderSyncFreshness.Scheduled,
    trigger: VaultSyncTrigger.Resume,
  }
  return { ...fixture, hint, request, other: first }
}

describe('provider synchronization', () => {
  test('a committed deletion hints peers only after both outboxes flush, without pulling locally', async () => {
    const { state, manager } = providerRound()
    state.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    const postMessage = vi.fn()
    const close = vi.fn()
    vi.stubGlobal(
      'BroadcastChannel',
      class {
        postMessage = postMessage
        close = close
      },
    )
    const callback = vi.fn()
    const request: Parameters<typeof state.scheduleSync>[0] = {
      callback,
      intervalMs: 60000,
      storeId: 'joiner-store',
    }
    state.scheduleSync(request)
    const remove = vi.spyOn(manager, 'delete_secret').mockResolvedValue()
    const flush = vi
      .spyOn(state, 'flushRemoteEventOutboxNow')
      .mockResolvedValue(
        ok({
          kind: EventOutboxFlushKind.RemoteOutboxFlushed,
          requestKind: EventOutboxRequestKind.Remote,
        }),
      )
    expect((await state.handleDeleteSecret('deleted-record')).isOk()).toBe(true)
    expect(remove).toHaveBeenCalledExactlyOnceWith('deleted-record')
    expect(flush).toHaveBeenCalledTimes(2)
    expect(postMessage).toHaveBeenCalledExactlyOnceWith('changed')
    expect(postMessage.mock.invocationCallOrder[0]).toBeGreaterThan(
      Math.max(...flush.mock.invocationCallOrder),
    )
    expect(callback).not.toHaveBeenCalled()
    expect(VaultStorageSynchronization.prototype.run).not.toHaveBeenCalled()
    const schedule = state.activeSyncSchedule
    if (!schedule) throw new Error('Expected an active schedule')
    const reset = vi.spyOn(schedule, 'localChange')
    flush.mockResolvedValueOnce(
      err(new NativeVaultStorageFailure(new Error('provider unavailable'))),
    )
    expect((await state.handleDeleteSecret('another-record')).isErr()).toBe(
      true,
    )
    expect(reset).toHaveBeenCalledOnce()
    expect(postMessage).toHaveBeenCalledOnce()
    state.clearUnlockedSession(false)
    expect(state.isSyncScheduled()).toBe(false)
    expect(close).toHaveBeenCalledOnce()
  })

  test('only complete unchanged scheduled reads back off and a failed pass restores the original cadence', async () => {
    vi.useFakeTimers()
    const { state } = providerRound()
    const sync = vi.mocked(VaultStorageSynchronization.prototype.run)
    const unchanged = approvedSyncResult(RemoteChange.Unchanged)
    sync.mockResolvedValue(ok(unchanged))
    const nextIdleInterval = vi.fn((current: number) =>
      state.runtimeConfig.next_vault_sync_interval_ms(1000, current),
    )
    const request: Parameters<typeof state.syncFromSyncProviders>[0] = {
      visibility: ProviderSyncVisibility.Quiet,
      freshness: ProviderSyncFreshness.Scheduled,
    }
    const checks: Array<ReturnType<typeof state.syncFromSyncProviders>> = []
    const schedule: Parameters<typeof state.scheduleSync>[0] = {
      callback: () => {
        checks.push(state.syncFromSyncProviders(request))
        return VaultSyncTick.Started
      },
      intervalMs: 1000,
      nextIdleInterval,
    }
    state.scheduleSync(schedule)
    await vi.advanceTimersByTimeAsync(1000)
    await Promise.all(checks)
    expect(nextIdleInterval).toHaveBeenCalledExactlyOnceWith(1000)
    await vi.advanceTimersByTimeAsync(1999)
    expect(checks).toHaveLength(1)
    sync.mockResolvedValueOnce(ok(approvedSyncResult()))
    await vi.advanceTimersByTimeAsync(1)
    await Promise.all(checks)
    expect(checks).toHaveLength(2)
    expect(nextIdleInterval).toHaveBeenCalledOnce()
    sync.mockResolvedValueOnce(
      err(new NativeVaultStorageFailure(new Error('provider unavailable'))),
    )
    await vi.advanceTimersByTimeAsync(1000)
    await Promise.all(checks)
    expect(checks).toHaveLength(3)
    expect(nextIdleInterval).toHaveBeenCalledOnce()
    await vi.advanceTimersByTimeAsync(1000)
    await Promise.all(checks)
    expect(checks).toHaveLength(4)
    expect(nextIdleInterval.mock.calls).toEqual([[1000], [1000]])
  })
  test('only a live unlocked idle resume reaches the discretionary provider path', async () => {
    const { state } = providerRound()
    state.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    state.localVaultPresent = true
    const clear = vi.spyOn(state, 'clearScheduledSyncInvalidationAlert')
    const schedule = vi
      .spyOn(state, 'scheduleSync')
      .mockImplementation(() => {})
    const ordinary = vi
      .spyOn(state, 'syncFromStorage')
      .mockResolvedValue(ok(ProviderSyncOutcome.Skipped))
    const providers = vi
      .spyOn(state, 'syncFromSyncProviders')
      .mockResolvedValue(ok(ProviderSyncOutcome.Skipped))
    state.startVaultSync()
    const request = schedule.mock.calls[0]?.[0]
    if (!request) throw new Error('Missing automatic schedule')
    request.callback(VaultSyncTrigger.Resume)
    expect(providers).toHaveBeenCalledExactlyOnceWith({
      freshness: ProviderSyncFreshness.Scheduled,
      trigger: VaultSyncTrigger.Resume,
      visibility: ProviderSyncVisibility.Quiet,
    })
    request.callback(VaultSyncTrigger.Periodic)
    expect(ordinary).toHaveBeenCalledTimes(2)
    await vi.waitFor(() => expect(providers).toHaveResolvedTimes(1))
    expect(clear).not.toHaveBeenCalled()
    state.isSaving = true
    request.callback(VaultSyncTrigger.Resume)
    state.isSaving = false
    state.deviceProtectionStatus = DeviceProtectionStatus.Passkey
    request.callback(VaultSyncTrigger.Resume)
    state.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    state.sessionEpoch++
    request.callback(VaultSyncTrigger.Resume)
    await Promise.resolve()
    expect(providers).toHaveBeenCalledOnce()
  })

  test('a standalone roster read cannot publish member handles after session replacement', async () => {
    const { state, hydrate, follow, manager } = providerRound()
    hydrate.mockImplementationOnce(async () => {
      state.sessionEpoch++
      return true
    })
    const result = await state.hydrateMultiDeviceState()
    expect(result.isErr()).toBe(true)
    expect(manager.list_vault_members).not.toHaveBeenCalled()
    expect(follow).not.toHaveBeenCalled()
  })

  test('an unchanged S3 wake still checks keyring without certifying a sync or reading joins twice', async () => {
    const { state, hint, merge, follow, request } = wakeRound()
    const mark = vi.spyOn(state, 'markSynced')
    expect(await state.syncFromSyncProviders(request)).toEqual(
      ok(ProviderSyncOutcome.Skipped),
    )
    expect(hint).toHaveBeenCalledOnce()
    expect(VaultStorageSynchronization.prototype.run).not.toHaveBeenCalled()
    expect(merge).not.toHaveBeenCalled()
    expect(follow).toHaveBeenCalledOnce()
    expect(state.updateProviderSyncMetadata).not.toHaveBeenCalled()
    expect(mark).not.toHaveBeenCalled()
  })

  test('a deferred mount cannot defer its active siblings', async () => {
    const { state, other, hint, merge, follow, request } = wakeRound()
    const mark = vi.spyOn(state, 'markSynced')
    state.providers = [...state.providers, other]
    expect(await state.syncFromSyncProviders(request)).toEqual(
      ok(ProviderSyncOutcome.Skipped),
    )
    expect(hint).toHaveBeenCalledOnce()
    expect(VaultStorageSynchronization.prototype.run).toHaveBeenCalledOnce()
    expect(merge).not.toHaveBeenCalled()
    expect(follow).toHaveBeenCalledOnce()
    expect(state.updateProviderSyncMetadata).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ providerId: other.id }),
    )
    expect(mark).not.toHaveBeenCalled()
  })

  test.each(['first', 'last'])(
    'a deferred S3 mount %s cannot hide a sibling failure',
    async (order) => {
      const { state, other, merge, follow, request } = wakeRound()
      state.providers =
        order === 'first'
          ? [...state.providers, other]
          : [other, ...state.providers]
      vi.mocked(
        VaultStorageSynchronization.prototype.run,
      ).mockResolvedValueOnce(
        err(new NativeVaultStorageFailure(new Error('provider unavailable'))),
      )
      expect(await state.syncFromSyncProviders(request)).toEqual(
        ok(ProviderSyncOutcome.FailureCaptured),
      )
      expect(merge).toHaveBeenCalledOnce()
      expect(follow).toHaveBeenCalledOnce()
      expect(state.updateProviderSyncMetadata).not.toHaveBeenCalled()
    },
  )

  test('an S3 wake requiring a full pull synchronizes normally', async () => {
    const { state, hint, request } = wakeRound()
    hint.mockResolvedValue(true)
    expect(await state.syncFromSyncProviders(request)).toEqual(
      ok(ProviderSyncOutcome.Synced),
    )
    expect(VaultStorageSynchronization.prototype.run).toHaveBeenCalledOnce()
  })

  test('a failed S3 wake probe preserves its operation, status and the resume origin', async () => {
    const { state, hint } = wakeRound()
    const source: NookFailure = {
      kind: 'provider',
      detail: {
        request: { kind: 's3', detail: 'wakeProbe' },
        cause: {
          kind: 'answered',
          detail: { status: 403, meaning: 'forbidden' },
        },
      },
    }
    hint.mockRejectedValue(new NookFailureFixture(source))
    const request: Parameters<typeof state.syncProviderById>[0] = {
      providerId: 'object-store',
      visibility: ProviderSyncVisibility.Quiet,
      failureHandling: ProviderSyncFailureHandling.Propagate,
      trigger: VaultSyncTrigger.Resume,
      rosterRound: new ProviderRosterRound(state),
    }
    const synced = await state.syncProviderById(request)
    const expected: NookFailure = {
      kind: 'flow',
      detail: {
        kind: 'providerSync',
        detail: { provider: 's3', origin: 'resume', source },
      },
    }
    expect(synced._unsafeUnwrapErr().failure).toEqual(expected)
    expect(state.updateProviderSyncMetadata).not.toHaveBeenCalled()
    expect(VaultStorageSynchronization.prototype.run).not.toHaveBeenCalled()
  })

  test('an unexpected bridge exception cannot certify the S3 mount', async () => {
    const { state, hint, request, merge, follow } = wakeRound()
    hint.mockRejectedValue(new Error('Unexpected bridge failure'))
    expect(await state.syncFromSyncProviders(request)).toEqual(
      ok(ProviderSyncOutcome.FailureCaptured),
    )
    expect(VaultStorageSynchronization.prototype.run).not.toHaveBeenCalled()
    expect(merge).toHaveBeenCalledOnce()
    expect(follow).toHaveBeenCalledOnce()
    expect(state.updateProviderSyncMetadata).not.toHaveBeenCalled()
  })

  test.each(['unconfirmed', 'legacy'])(
    'a %s mount cannot use an S3 wake hint',
    async (mode) => {
      const { state, hint, request, eventLog, merge } = wakeRound()
      if (mode === 'legacy') eventLog.mockReturnValue(false)
      else
        state.providers = state.providers.map((provider): StorageProvider => ({
          ...provider,
          syncCheckpoint: { state: 'neverSynced' },
        }))
      const expected =
        mode === 'legacy'
          ? ProviderSyncOutcome.Synced
          : ProviderSyncOutcome.Skipped
      expect(await state.syncFromSyncProviders(request)).toEqual(ok(expected))
      expect(hint).not.toHaveBeenCalled()
      expect(VaultStorageSynchronization.prototype.run).toHaveBeenCalledOnce()
      expect(merge).toHaveBeenCalledOnce()
      expect(state.updateProviderSyncMetadata).toHaveBeenCalledTimes(
        mode === 'legacy' ? 1 : 0,
      )
    },
  )

  test('a hint cannot defer manual, forced or periodic checks', async () => {
    const { state, hint, request } = wakeRound()
    const forced: typeof request = {
      ...request,
      freshness: ProviderSyncFreshness.Forced,
    }
    const periodic: typeof request = {
      ...request,
      trigger: VaultSyncTrigger.Periodic,
    }
    expect(await state.manualSync()).toEqual(ok(ProviderSyncOutcome.Synced))
    expect(await state.syncFromSyncProviders(forced)).toEqual(
      ok(ProviderSyncOutcome.Synced),
    )
    expect(await state.syncFromSyncProviders(periodic)).toEqual(
      ok(ProviderSyncOutcome.Synced),
    )
    expect(hint).not.toHaveBeenCalled()
    expect(VaultStorageSynchronization.prototype.run).toHaveBeenCalledTimes(3)
  })

  test.each(['manual', 'scheduled', 'fan-out'])(
    'a %s round pulls each provider once and reconciles the keyring once',
    async (trigger) => {
      const { state, follow, merge, hydrate } = providerRound()
      const request: Parameters<VaultState['syncFromSyncProviders']>[0] = {
        visibility: ProviderSyncVisibility.Quiet,
        freshness: ProviderSyncFreshness.Scheduled,
      }
      const result = await (trigger === 'manual'
        ? state.manualSync()
        : trigger === 'scheduled'
          ? state.syncFromSyncProviders(request)
          : state.runFanOutSyncToProviders(ProviderSyncVisibility.Quiet))
      expect(result).toEqual(ok(ProviderSyncOutcome.Synced))
      expect(VaultStorageSynchronization.prototype.run).toHaveBeenCalledTimes(2)
      expect(merge).not.toHaveBeenCalled()
      expect(hydrate).toHaveBeenCalledOnce()
      expect(follow).toHaveBeenCalledOnce()
      expect(state.updateProviderSyncMetadata).toHaveBeenCalledTimes(2)
    },
  )

  test('a replaced session discards an in-flight result without refreshing the replacement vault', async () => {
    const { state, follow, merge } = providerRound()
    const result = approvedSyncResult()
    vi.mocked(VaultStorageSynchronization.prototype.run).mockImplementationOnce(
      async () => {
        state.sessionEpoch++
        return ok(result)
      },
    )
    expect(await state.manualSync()).toEqual(ok(ProviderSyncOutcome.Skipped))
    expect(result.free).toHaveBeenCalledOnce()
    expect(state.applyVaultSyncResult).not.toHaveBeenCalled()
    expect(state.updateProviderSyncMetadata).not.toHaveBeenCalled()
    expect(merge).not.toHaveBeenCalled()
    expect(follow).not.toHaveBeenCalled()
  })

  test('a replaced binding under the same row id cannot borrow a prior pull', async () => {
    const { state, merge } = providerRound()
    vi.mocked(state.updateProviderSyncMetadata).mockImplementationOnce(
      async () => {
        state.providers = state.providers.map((row) =>
          row.id === 'joiner-provider'
            ? {
                ...row,
                provider: {
                  type: 'github',
                  token: 'TEST-ONLY-replacement',
                  repository: { state: 'repository', value: 'replacement' },
                },
              }
            : row,
        )
        return ok(ProviderSyncMetadataUpdateOutcome.Updated)
      },
    )
    await state.manualSync()
    expect(merge).toHaveBeenCalledOnce()
  })

  test('in-place credential rotation cannot inherit a completed pull', async () => {
    const { state, merge } = providerRound()
    vi.mocked(state.updateProviderSyncMetadata).mockImplementationOnce(
      async () => {
        const github = state.providers[0]?.provider
        if (github?.type !== 'github') throw new Error('Expected GitHub mount')
        github.token = 'TEST-ONLY-rotated'
        return ok(ProviderSyncMetadataUpdateOutcome.Updated)
      },
    )
    await state.manualSync()
    expect(merge).toHaveBeenCalledOnce()
  })

  test.each(['remote', 'local folder'])(
    'a queued %s pull never uses the replacement session',
    async (kind) => {
      const { state, manager, follow } = providerRound()
      const first = state.providers[0]
      if (!first) throw new Error('Missing mount')
      const folderRequest: Parameters<
        typeof ProviderRowFixture.localFolder
      >[0] = { id: first.id, storeId: first.storeId }
      if (kind === 'local folder')
        state.providers = [ProviderRowFixture.localFolder(folderRequest)]
      const local = vi.spyOn(manager, 'sync_local_folder_provider_row_js')
      const queued = async <Value, Failure = VaultStorageFailure>(
        operation: () =>
          Result<Value, Failure> | Promise<Result<Value, Failure>>,
      ): Promise<Result<Value, Failure>> => {
        state.sessionEpoch++
        return operation()
      }
      state.enqueueStorage = queued
      expect(await state.manualSync()).toEqual(ok(ProviderSyncOutcome.Skipped))
      expect(local).not.toHaveBeenCalled()
      expect(VaultStorageSynchronization.prototype.run).not.toHaveBeenCalled()
      expect(state.updateProviderSyncMetadata).not.toHaveBeenCalled()
      expect(follow).not.toHaveBeenCalled()
    },
  )

  test('a replaced row cannot receive the old result or first checkpoint', async () => {
    const { state, merge } = providerRound()
    state.providers = state.providers.slice(0, 1)
    const result = approvedSyncResult()
    vi.mocked(VaultStorageSynchronization.prototype.run).mockImplementationOnce(
      async () => {
        const github = state.providers[0]?.provider
        if (github?.type !== 'github') throw new Error('Missing mount')
        github.token = 'TEST-ONLY-replacement'
        return ok(result)
      },
    )
    expect(await state.manualSync()).toEqual(ok(ProviderSyncOutcome.Skipped))
    expect(state.applyVaultSyncResult).not.toHaveBeenCalled()
    expect(result.free).toHaveBeenCalledOnce()
    expect(state.updateProviderSyncMetadata).not.toHaveBeenCalled()
    expect(merge).toHaveBeenCalledOnce()
  })

  test('a legacy pull still reads remote joins once for every provider', async () => {
    const { state, eventLog, follow, merge } = providerRound()
    eventLog.mockReturnValue(false)
    expect(await state.manualSync()).toEqual(ok(ProviderSyncOutcome.Synced))
    expect(merge).toHaveBeenCalledTimes(2)
    expect(follow).toHaveBeenCalledOnce()
  })

  test('a captured provider failure cannot prove its roster is current', async () => {
    const { state, merge } = providerRound()
    const failure = new NativeVaultStorageFailure(
      new Error('provider unavailable'),
    )
    vi.mocked(VaultStorageSynchronization.prototype.run).mockResolvedValueOnce(
      err(failure),
    )
    const mark = vi.spyOn(state, 'markSynced')
    expect(await state.manualSync()).toEqual(
      ok(ProviderSyncOutcome.FailureCaptured),
    )
    expect(merge).toHaveBeenCalledOnce()
    expect(mark).not.toHaveBeenCalled()
  })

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
    const failure = new NativeVaultStorageFailure(
      new Error('provider unavailable'),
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

    const expected: NookFailure = {
      kind: 'flow',
      detail: {
        kind: 'providerSync',
        detail: {
          provider: 'github',
          origin: 'periodic',
          source: failure.failure,
        },
      },
    }
    expect(synchronized.isErr()).toBe(true)
    if (synchronized.isErr())
      expect(synchronized.error.failure).toEqual(expected)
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

  test('the first published Drive pull hydrates the roster without pulling Drive twice', async () => {
    const { state, publish, merge, hydrate, follow } = publishedDrive()
    expect(await publish()).toEqual(ok(ProviderSyncOutcome.Synced))
    expect(VaultStorageSynchronization.prototype.run).toHaveBeenCalledOnce()
    expect(merge).not.toHaveBeenCalled()
    expect(hydrate).toHaveBeenCalledOnce()
    expect(follow).toHaveBeenCalledOnce()
    expect(follow).toHaveBeenCalledBefore(
      vi.mocked(state.updateProviderSyncMetadata),
    )
    expect(state.updateProviderSyncMetadata).toHaveBeenCalledOnce()
  })

  test('published Drive evidence does not cover a sibling mount or legacy pull', async () => {
    const { state, publish, merge, eventLog } = publishedDrive()
    state.providers.push(githubProvider())
    expect(await publish()).toEqual(ok(ProviderSyncOutcome.Synced))
    expect(merge).toHaveBeenCalledOnce()
    merge.mockClear()
    eventLog.mockReturnValue(false)
    expect(await publish()).toEqual(ok(ProviderSyncOutcome.Synced))
    expect(merge).toHaveBeenCalledTimes(2)
  })

  test.each(['session', 'mount'])(
    'changing the %s during publication discards the stale Drive result',
    async (change) => {
      const { state, publish, merge, follow } = publishedDrive()
      const result = approvedSyncResult()
      vi.mocked(
        VaultStorageSynchronization.prototype.run,
      ).mockImplementationOnce(async () => {
        if (change === 'session') state.sessionEpoch++
        else
          state.providers = [
            ProviderRowFixture.googleDriveIn({
              request: {
                id: 'drive',
                storeId: scopedProviderVault('joiner-store'),
              },
              folderId: 'other-folder',
            }),
          ]
        return ok(result)
      })
      expect(await publish()).toEqual(ok(ProviderSyncOutcome.Skipped))
      expect(result.free).toHaveBeenCalledOnce()
      expect(state.applyVaultSyncResult).not.toHaveBeenCalled()
      expect(merge).not.toHaveBeenCalled()
      expect(follow).not.toHaveBeenCalled()
      expect(state.updateProviderSyncMetadata).not.toHaveBeenCalled()
    },
  )

  test('session change during keyring reconciliation prevents the first Drive checkpoint', async () => {
    const { state, publish, follow } = publishedDrive()
    follow.mockImplementationOnce(async () => {
      state.sessionEpoch++
      return ok(KeyringActionOutcome.Completed)
    })
    expect(await publish()).toEqual(ok(ProviderSyncOutcome.Skipped))
    expect(state.updateProviderSyncMetadata).not.toHaveBeenCalled()
  })

  test('a failed roster refresh leaves the first checkpoint unset', async () => {
    const { state } = providerSyncScenario(true)
    const failure = new NativeVaultStorageFailure(
      new Error('provider unavailable'),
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
