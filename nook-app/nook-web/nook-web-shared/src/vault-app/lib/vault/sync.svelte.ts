import { I18N_KEYS } from "../../../generated/i18n-keys";
import { ProviderSyncFailures } from "$lib/vault/provider-sync-failure";
import {
  ActiveVaultSyncSchedule,
  type VaultSyncAvailability,
  VaultSyncTick,
  VaultSyncTrigger,
} from "$lib/vault/sync-schedule";
import { ActiveVaultKind } from "$lib/vault/state/provider.svelte";
import { ProviderRosterRound } from "$lib/vault/provider-roster-round.svelte";
import type { OAuthFailure } from "$lib/auth/oauth-failure";
import { ProviderSyncOutcome } from "$lib/vault/provider-sync.svelte";
import {
  NativeVaultStorageFailure,
  VaultStorageFailure,
} from "$lib/runtime/storage-failure";
import { err as storageErr, ok as storageOk, type Result } from "neverthrow";
import {
  VaultStorageFailure as StorageOperationFailure,
  VaultStorageFailureKind as StorageOperationFailureKind,
} from "$lib/runtime/storage-failure";

/** Sync actions that snapshot reactive Svelte state at WASM boundaries. */
import type {
  ProviderSyncMetadataRequest,
  EventOutboxFlushOutcome,
  LocalSaveFanOutOutcome,
  RosterHydrationOutcome,
  SyncActionsContext,
  SyncFromProvidersRequest,
  NookStorageConnection,
  VaultSyncApplicationOutcome,
} from "$lib/vault/action-contexts";
import {
  EventOutboxFlushKind,
  RosterHydrationKind,
} from "$lib/vault/action-contexts";
import { browserLogRuntime } from "$lib/runtime/log";
import {
  isoTimestamp,
  VaultStorageSynchronization,
  type JoinRequest,
} from "$lib/nook";
import {
  NookManagerStoreScope,
  JoinEnrollmentState,
  ProviderSyncFailureHandling,
  ProviderSyncFreshness,
  ProviderSyncVisibility,
  update_provider_sync_metadata,
  VaultStorageSyncDecision,
  VaultSyncTimerStartDecision,
  VaultSyncTimerTickDecision,
} from "$app-wasm";
import {
  ProviderEventOutbox,
  EventOutboxRequestKind,
  EventOutboxTargetKind,
  type EventOutboxRequest,
  type EventOutboxTarget,
} from "$lib/vault/sync-operation-state";
import { ExtensionSyncPublication } from "$lib/vault/sync-extension-bridge";
import { ProviderSyncActions } from "$lib/vault/provider-sync.svelte";
import { VaultOperationStale } from "$lib/runtime/vault-operation-stale";
import { PaintOpportunity } from "$lib/runtime/paint-opportunity";

export { VaultSyncRuntimeActions } from "$lib/vault/sync-runtime";

export { ExtensionSyncPublication };

export * from "$lib/vault/sync-resolution";

export type VaultSynchronizationResult = Result<
  ProviderSyncOutcome,
  StorageOperationFailure | OAuthFailure
>;

interface AutomaticSyncResult {
  readonly sessionEpoch: number;
  readonly errorMsgRevision: number;
  readonly synchronized: VaultSynchronizationResult;
}

export enum ProviderSyncMetadataUpdateOutcome {
  Updated = "updated",
}

const log = browserLogRuntime.createLogger("vault-sync");

interface EventOutboxTargetSelection {
  readonly request: EventOutboxRequest;
}

interface RemoteEventOutboxFlush {
  readonly request: EventOutboxRequest;
}

type SyncFromProvidersExecution = SyncFromProvidersRequest;

type RosterHydrationSnapshot = {
  readonly pendingJoins: JoinRequest[];
  readonly vaultMembers: SyncActionsContext["vaultMembers"];
};

type ProviderSyncBatch = {
  readonly trigger?: VaultSyncTrigger;
  readonly visibility: ProviderSyncVisibility;
  readonly rosterRound: ProviderRosterRound;
};

type FanOutSyncExecution = {
  readonly visibility: ProviderSyncVisibility;
};

type StorageSyncExecution = {
  readonly trigger?: VaultSyncTrigger;
  readonly freshness: ProviderSyncFreshness;
};

export { ProviderSyncActions } from "$lib/vault/provider-sync.svelte";

export type RosterHydrationResult = Result<
  RosterHydrationOutcome,
  StorageOperationFailure | OAuthFailure
>;

/** Owns browser orchestration for one sync.svelte context. */
export class VaultSyncActions {
  constructor(private readonly state: SyncActionsContext) {}

  private automaticSyncBelongsToCurrentSession(sessionEpoch: number): boolean {
    const state = this.state;
    return (
      state.sessionEpoch === sessionEpoch &&
      state.clientPolicy.vault_sync_timer_start_decision(
        state.isAuthenticated,
        state.deviceProtectionReady,
        state.joinEnrollmentPrompt,
        state.awaitingJoinApproval,
      ) === VaultSyncTimerStartDecision.Start
    );
  }

  private handleAutomaticSyncResult({
    sessionEpoch,
    errorMsgRevision,
    synchronized,
  }: AutomaticSyncResult): void {
    const state = this.state;
    if (synchronized.isErr()) {
      if (!this.automaticSyncBelongsToCurrentSession(sessionEpoch)) {
        log.warn(
          `discarded late automatic sync failure: ${synchronized.error.kind}`,
        );
        return;
      }
      const report = synchronized.error.report(I18N_KEYS.AuthStorageSyncFailed);
      const warning: Parameters<typeof log.warnWithContext>[0] = {
        message: "automatic sync failed",
        serializedContext: JSON.stringify(report),
      };
      log.warnWithContext(warning);
      const message = state.t(report.messageKey);
      state.errorMsg = message;
      if (
        synchronized.error.kind ===
        StorageOperationFailureKind.GenerationUnavailable
      ) {
        const ownership: Parameters<
          typeof state.recordScheduledSyncInvalidationAlert
        >[0] = { sessionEpoch, message };
        state.recordScheduledSyncInvalidationAlert(ownership);
      }
      return;
    }
    if (
      synchronized.value !== ProviderSyncOutcome.Synced ||
      !this.automaticSyncBelongsToCurrentSession(sessionEpoch) ||
      state.localDataDeletionStarted
    )
      return;
    const clearance: Parameters<
      typeof state.clearScheduledSyncInvalidationAlert
    >[0] = { sessionEpoch, errorMsgRevision };
    state.clearScheduledSyncInvalidationAlert(clearance);
  }

  async hydrateMultiDeviceState(
    round?: ProviderRosterRound,
  ): Promise<RosterHydrationResult> {
    const state = this.state;
    if (!state.hasManager || !state.isAuthenticated) {
      const outcome: RosterHydrationOutcome = {
        kind: RosterHydrationKind.Skipped,
      };
      return storageOk(outcome);
    }
    const reads = new ProviderRosterRound(state);
    const stale = (): boolean =>
      !reads.current || Boolean(round && !round.current);
    const replaced = (): VaultStorageFailure =>
      new VaultStorageFailure(StorageOperationFailureKind.GenerationChanged);
    const mergedJoins: JoinRequest[] = [];
    try {
      for (const provider of reads.providers) {
        if (stale() || !reads.accepts(provider.id))
          return storageErr(replaced());
        if (round?.includes(provider)) continue;
        if (provider.provider.type === "local-folder") {
          const localSync: Parameters<
            ProviderSyncActions["syncLocalFolderProvider"]
          >[0] = { provider, rosterRound: reads };
          const synced = await new ProviderSyncActions(
            state,
          ).syncLocalFolderProvider(localSync);
          if (synced.isErr()) {
            return storageErr(synced.error);
          }
          continue;
        }
        const connection = state.providerWasmArgs(provider);
        const joins = await state.enqueueStorage(async () => {
          if (stale() || !reads.accepts(provider.id))
            return storageErr(replaced());
          const admitted = state.admitManager();
          if (admitted.isErr()) return storageErr(admitted.error);
          try {
            return storageOk(
              await admitted.value.merge_remote_joins_from_provider(connection),
            );
          } catch (failure) {
            return storageErr(new NativeVaultStorageFailure(failure));
          }
        });
        if (joins.isErr()) {
          return storageErr(joins.error);
        }
        mergedJoins.push(...joins.value);
        if (!reads.accepts(provider.id)) return storageErr(replaced());
      }
      const snapshot = await state.enqueueStorage(async () => {
        if (stale() || !reads.mountsCurrent) return storageErr(replaced());
        const admitted = state.admitManager();
        if (admitted.isErr()) return storageErr(admitted.error);
        try {
          await admitted.value.ensure_vault_roster_hydrated_js();
          if (stale() || !reads.mountsCurrent) return storageErr(replaced());
        } catch (failure) {
          return storageErr(new NativeVaultStorageFailure(failure));
        }
        let pendingJoins: JoinRequest[];
        try {
          pendingJoins = admitted.value.list_pending_joins();
        } catch (failure) {
          return storageErr(new NativeVaultStorageFailure(failure));
        }
        try {
          const rosterSnapshot: RosterHydrationSnapshot = {
            pendingJoins,
            vaultMembers: admitted.value.list_vault_members(),
          };
          return storageOk(rosterSnapshot);
        } catch (failure) {
          for (const join of pendingJoins) join.free();
          return storageErr(new NativeVaultStorageFailure(failure));
        }
      });
      if (snapshot.isErr()) {
        return storageErr(snapshot.error);
      }
      if (stale() || !reads.mountsCurrent) {
        for (const join of snapshot.value.pendingJoins) join.free();
        for (const member of snapshot.value.vaultMembers) member.free();
        return storageErr(replaced());
      }
      for (const join of state.pendingJoins) join.free();
      for (const member of state.vaultMembers) member.free();
      state.pendingJoins =
        snapshot.value.pendingJoins.length > 0
          ? snapshot.value.pendingJoins
          : mergedJoins.splice(0);
      state.vaultMembers = snapshot.value.vaultMembers;
      const outcome: RosterHydrationOutcome = {
        kind: RosterHydrationKind.Hydrated,
        pendingJoinCount: state.pendingJoins.length,
        vaultMemberCount: state.vaultMembers.length,
      };
      return storageOk(outcome);
    } finally {
      for (const join of mergedJoins) join.free();
    }
  }

  async syncFromSyncProviders({
    trigger = VaultSyncTrigger.Periodic,
    visibility,
    freshness,
  }: SyncFromProvidersExecution): Promise<VaultSynchronizationResult> {
    const state = this.state;
    const manager = state.admitManager();
    if (manager.isErr()) return storageErr(manager.error);
    let shouldSync: boolean;
    try {
      shouldSync = state.clientPolicy.should_sync_from_providers(
        freshness === ProviderSyncFreshness.Forced,
        state.isVerifying,
        state.isSaving,
        state.isInviteBusy,
        state.isSyncing,
        state.syncProviders.length,
      );
    } catch (failure) {
      return storageErr(new NativeVaultStorageFailure(failure));
    }
    if (!shouldSync) return storageOk(ProviderSyncOutcome.Skipped);
    const rosterRound = new ProviderRosterRound(state);
    const confirmIdle =
      freshness === ProviderSyncFreshness.Scheduled &&
      trigger === VaultSyncTrigger.Periodic &&
      state.activeSyncSchedule &&
      state.activeSyncSchedule.idleConfirmation();
    state.isSyncing = true;
    try {
      await PaintOpportunity.next();
      const batch: ProviderSyncBatch = {
        visibility,
        rosterRound,
        ...(freshness === ProviderSyncFreshness.Scheduled && { trigger }),
      };
      const synchronized = await this.synchronizeProviders(batch);
      if (synchronized.isErr()) return synchronized;
      if (!rosterRound.current || rosterRound.allDeferred)
        return storageOk(ProviderSyncOutcome.Skipped);
      const publication = await new ExtensionSyncPublication(
        state,
      ).publishExtensionEventLogUpdateForVault();
      if (publication.isErr()) return storageErr(publication.error);
      if (!rosterRound.current) return storageOk(ProviderSyncOutcome.Skipped);
      if (synchronized.value === ProviderSyncOutcome.Synced) {
        state.markSynced(Date.now());
        if (
          confirmIdle &&
          state.isAuthenticated &&
          state.joinEnrollmentPrompt === JoinEnrollmentState.None &&
          !state.awaitingJoinApproval &&
          state.pendingJoins.length === 0 &&
          rosterRound.allUnchanged
        )
          confirmIdle();
      }
      return synchronized;
    } finally {
      state.isSyncing = false;
    }
  }

  private async synchronizeProviders({
    trigger,
    visibility,
    rosterRound,
  }: ProviderSyncBatch): Promise<VaultSynchronizationResult> {
    const state = this.state;
    let outcome = ProviderSyncOutcome.Synced;
    for (const provider of rosterRound.providers) {
      if (!rosterRound.current) return storageOk(ProviderSyncOutcome.Skipped);
      const syncRequest: Parameters<typeof state.syncProviderById>[0] = {
        providerId: provider.id,
        ...(trigger && { trigger }),
        rosterRound,
        visibility,
        failureHandling: ProviderSyncFailureHandling.Capture,
      };
      const synchronized = await state.syncProviderById(syncRequest);
      if (synchronized.isErr()) return synchronized;
      if (
        synchronized.value === ProviderSyncOutcome.FailureCaptured ||
        outcome === ProviderSyncOutcome.Synced
      )
        outcome = synchronized.value;
    }
    if (!rosterRound.current) return storageOk(ProviderSyncOutcome.Skipped);
    if (state.isAuthenticated && rosterRound.providers.length > 0) {
      const roster = await state.hydrateMultiDeviceState(rosterRound);
      if (roster.isErr()) return storageErr(roster.error);
      if (!rosterRound.mountsCurrent)
        return storageOk(ProviderSyncOutcome.Skipped);
    }
    return storageOk(outcome);
  }

  async runFanOutSyncToProviders({
    visibility,
  }: FanOutSyncExecution): Promise<VaultSynchronizationResult> {
    const state = this.state;
    if (state.isFanOutSyncing) return storageOk(ProviderSyncOutcome.Skipped);
    state.isFanOutSyncing = true;
    try {
      const batch: ProviderSyncBatch = {
        visibility,
        rosterRound: new ProviderRosterRound(state),
      };
      return await this.synchronizeProviders(batch);
    } finally {
      state.isFanOutSyncing = false;
    }
  }

  async runFanOutSyncAfterLocalSave(): Promise<
    Result<LocalSaveFanOutOutcome, StorageOperationFailure>
  > {
    const state = this.state;
    const schedule = state.activeSyncSchedule;
    if (schedule) schedule.localChange();
    const epoch = state.sessionEpoch;
    const vault = state.activeVault;
    const publication = await new ExtensionSyncPublication(
      state,
    ).publishExtensionEventLogUpdateForVault();
    if (publication.isErr()) return storageErr(publication.error);
    if (!state.deviceProtectionReady) {
      const outcome: LocalSaveFanOutOutcome = {
        publishedEventRecordCount: publication.value.publishedRecordCount,
        outboxFlushes: [],
      };
      return storageOk(outcome);
    }
    if (state.syncProviders.length === 0) {
      const request: EventOutboxRequest = {
        kind: EventOutboxRequestKind.Default,
      };
      const flush = await state.flushRemoteEventOutboxNow(request);
      if (flush.isErr()) return storageErr(flush.error);
      const outcome: LocalSaveFanOutOutcome = {
        publishedEventRecordCount: publication.value.publishedRecordCount,
        outboxFlushes: [flush.value],
      };
      return storageOk(outcome);
    }
    const outboxFlushes: EventOutboxFlushOutcome[] = [];
    for (const provider of state.syncProviders) {
      const flushed = await state.flushRemoteEventOutboxNow(
        new ProviderEventOutbox(provider).request(),
      );
      if (flushed.isErr()) return storageErr(flushed.error);
      outboxFlushes.push(flushed.value);
    }
    if (
      schedule &&
      schedule === state.activeSyncSchedule &&
      epoch === state.sessionEpoch &&
      vault === state.activeVault &&
      state.isAuthenticated &&
      state.deviceProtectionReady &&
      !state.localDataDeletionStarted &&
      outboxFlushes.some(
        (flush) => flush.kind !== EventOutboxFlushKind.Unavailable,
      )
    )
      schedule.notifyPeers();
    const outcome: LocalSaveFanOutOutcome = {
      publishedEventRecordCount: publication.value.publishedRecordCount,
      outboxFlushes,
    };
    return storageOk(outcome);
  }

  eventOutboxTarget({
    request,
  }: EventOutboxTargetSelection): Result<
    EventOutboxTarget,
    StorageOperationFailure
  > {
    const state = this.state;
    const unavailable: EventOutboxTarget = {
      kind: EventOutboxTargetKind.Unavailable,
    };
    if (request.kind === EventOutboxRequestKind.LocalFolder) {
      const target: EventOutboxTarget = {
        kind: EventOutboxTargetKind.LocalFolder,
        provider: request.provider,
      };
      return storageOk(target);
    }
    if (request.kind === EventOutboxRequestKind.Remote) {
      const target: EventOutboxTarget = {
        kind: EventOutboxTargetKind.Remote,
        args: state.providerWasmArgs(request.provider),
      };
      return storageOk(target);
    }
    if (state.syncProviders[0]?.provider.type === "local-folder") {
      const target: EventOutboxTarget = {
        kind: EventOutboxTargetKind.LocalFolder,
        provider: state.syncProviders[0],
      };
      return storageOk(target);
    }
    if (state.syncProviders.length > 0) {
      const [syncProvider] = state.syncProviders;
      if (!syncProvider) return storageOk(unavailable);
      const target: EventOutboxTarget = {
        kind: EventOutboxTargetKind.Remote,
        args: state.providerWasmArgs(syncProvider),
      };
      return storageOk(target);
    }
    // With no saved row, the draft in use is the target once it has its
    // credentials; a draft with a gap fails rather than flushing nowhere.
    switch (state.credentialReadiness().state) {
      case "required":
        return storageOk(unavailable);
      case "ready":
        return state.wasmStorageArgs().map((args): EventOutboxTarget => ({
          kind: EventOutboxTargetKind.Remote,
          args,
        }));
    }
  }

  async flushRemoteEventOutboxNow({
    request,
  }: RemoteEventOutboxFlush): Promise<
    Result<EventOutboxFlushOutcome, StorageOperationFailure>
  > {
    const state = this.state;
    const admitted = state.admitManager();
    if (admitted.isErr()) return storageErr(admitted.error);
    const targetSelection: EventOutboxTargetSelection = { request };
    const selected = this.eventOutboxTarget(targetSelection);
    if (selected.isErr()) return storageErr(selected.error);
    const target = selected.value;
    if (target.kind === EventOutboxTargetKind.LocalFolder) {
      const localSync: Parameters<
        ProviderSyncActions["syncLocalFolderProvider"]
      >[0] = {
        provider: target.provider,
      };
      const synced = await new ProviderSyncActions(
        state,
      ).syncLocalFolderProvider(localSync);
      if (synced.isErr()) return storageErr(synced.error);
      const localFolderOutcome: EventOutboxFlushOutcome = {
        kind: EventOutboxFlushKind.LocalFolderSynchronized,
        outcome: ProviderSyncOutcome.Synced,
      };
      return storageOk(localFolderOutcome);
    }
    if (target.kind === EventOutboxTargetKind.Unavailable) {
      const outcome: EventOutboxFlushOutcome = {
        kind: EventOutboxFlushKind.Unavailable,
      };
      return storageOk(outcome);
    }
    const flushed = await state.enqueueStorage(async () => {
      const admitted = state.admitManager();
      if (admitted.isErr()) return storageErr(admitted.error);
      try {
        await admitted.value.flush_event_outbox_for_provider(target.args);
        const remoteOutboxOutcome: EventOutboxFlushOutcome = {
          kind: EventOutboxFlushKind.RemoteOutboxFlushed,
          requestKind: request.kind,
        };
        return storageOk(remoteOutboxOutcome);
      } catch (failure) {
        return storageErr(new NativeVaultStorageFailure(failure));
      }
    });
    return flushed;
  }

  async updateProviderSyncMetadata({
    providerId,
    yaml,
    revision,
    rosterRound,
  }: ProviderSyncMetadataRequest): Promise<
    Result<ProviderSyncMetadataUpdateOutcome, StorageOperationFailure>
  > {
    const state = this.state;
    try {
      const persisted = await state.updateStoredProviders<VaultStorageFailure>(
        ({ snapshot, manager }) => {
          if (rosterRound) {
            const stored = snapshot.providers.find(
              (row) => row.id === providerId,
            );
            if (
              !stored ||
              !rosterRound.accepts(providerId) ||
              !rosterRound.sameMount(stored)
            )
              return storageErr(
                new VaultStorageFailure(
                  StorageOperationFailureKind.GenerationChanged,
                ),
              );
          }
          const storeId = manager.vaultStoreId;
          const scope = storeId
            ? NookManagerStoreScope.scoped(storeId)
            : NookManagerStoreScope.unscoped();
          try {
            return storageOk(
              update_provider_sync_metadata(
                snapshot,
                providerId,
                yaml,
                revision,
                scope,
                isoTimestamp(),
              ),
            );
          } finally {
            scope.free();
          }
        },
      );
      if (persisted.isErr()) return storageErr(persisted.error);
      return storageOk(ProviderSyncMetadataUpdateOutcome.Updated);
    } finally {
      revision.free();
    }
  }

  startVaultSync() {
    const state = this.state;
    state.stopVaultSync();
    const startDecision = state.clientPolicy.vault_sync_timer_start_decision(
      state.isAuthenticated,
      state.deviceProtectionReady,
      state.joinEnrollmentPrompt,
      state.awaitingJoinApproval,
    );
    switch (startDecision) {
      case VaultSyncTimerStartDecision.SkipDeviceProtectionLocked:
        log.debug("vault sync timer skipped (device identity locked)");
        return;
      case VaultSyncTimerStartDecision.SkipNoRemoteUpdates:
        log.debug("vault sync timer skipped (no remote updates needed)");
        return;
      case VaultSyncTimerStartDecision.Start:
        break;
    }
    const syncIntervalConfig = import.meta.env.VITE_VAULT_SYNC_INTERVAL_MS;
    const intervalMs =
      typeof syncIntervalConfig === "string"
        ? state.runtimeConfig.resolve_vault_sync_interval_ms(syncIntervalConfig)
        : state.runtimeConfig.resolve_default_vault_sync_interval_ms();
    log.info("vault sync timer started");
    const activeVault = state.activeVault;
    const availability: VaultSyncAvailability = {
      localOnly: () => {
        const providers = state.syncProviders;
        return (
          providers.length > 0 &&
          providers.every((row) => row.provider.type === "local-folder")
        );
      },
    };
    if (
      state.isAuthenticated &&
      ActiveVaultSyncSchedule.available(availability)
    ) {
      const sessionEpoch = state.sessionEpoch;
      const errorMsgRevision = state.errorMsgRevision;
      void state
        .syncFromStorage(ProviderSyncFreshness.Scheduled)
        .then((synchronized) => {
          const automaticSyncResult: AutomaticSyncResult = {
            sessionEpoch,
            errorMsgRevision,
            synchronized,
          };
          this.handleAutomaticSyncResult(automaticSyncResult);
        });
    }
    const scheduledEpoch = state.sessionEpoch;
    const scheduleSyncArgs: Parameters<typeof state.scheduleSync>[0] = {
      ...availability,
      ...(state.isAuthenticated && activeVault.kind === ActiveVaultKind.Open
        ? { storeId: activeVault.storeId }
        : {}),
      nextIdleInterval: (current) =>
        state.runtimeConfig.next_vault_sync_interval_ms(intervalMs, current),
      callback: (trigger = VaultSyncTrigger.Periodic) => {
        if (
          state.localDataDeletionStarted ||
          activeVault !== state.activeVault ||
          !this.automaticSyncBelongsToCurrentSession(scheduledEpoch)
        )
          return VaultSyncTick.Skipped;
        const tickDecision = state.clientPolicy.vault_sync_timer_tick_decision(
          state.isVerifying,
          state.isSaving,
          state.isSyncing,
          state.isInviteBusy,
          state.isAuthenticated,
          state.joinEnrollmentPrompt,
          state.awaitingJoinApproval,
          state.syncProviders.length,
        );
        if (tickDecision === VaultSyncTimerTickDecision.SkipBusy)
          return VaultSyncTick.Busy;
        if (tickDecision !== VaultSyncTimerTickDecision.Sync) {
          return VaultSyncTick.Skipped;
        }
        const sessionEpoch = state.sessionEpoch;
        const errorMsgRevision = state.errorMsgRevision;
        const request: StorageSyncExecution = {
          freshness: ProviderSyncFreshness.Scheduled,
          trigger,
        };
        const operation =
          trigger === VaultSyncTrigger.Resume
            ? this.syncFromStorage(request)
            : state.syncFromStorage(ProviderSyncFreshness.Scheduled);
        void operation.then((synchronized) => {
          const automaticSyncResult: AutomaticSyncResult = {
            sessionEpoch,
            errorMsgRevision,
            synchronized,
          };
          this.handleAutomaticSyncResult(automaticSyncResult);
        });
        return VaultSyncTick.Started;
      },
      intervalMs,
    };
    state.scheduleSync(scheduleSyncArgs);
  }

  stopVaultSync() {
    const state = this.state;
    if (state.stopScheduledSync()) {
      log.debug("vault sync timer stopped");
    }
  }

  async syncFromStorage({
    trigger = VaultSyncTrigger.Periodic,
    freshness,
  }: StorageSyncExecution): Promise<VaultSynchronizationResult> {
    const state = this.state;
    const manager = state.admitManager();
    if (manager.isErr()) return storageErr(manager.error);
    let decision: VaultStorageSyncDecision;
    const remoteCredentials = state.hasRemoteCredentials();
    try {
      decision = state.clientPolicy.vault_storage_sync_decision(
        freshness,
        state.isVerifying,
        state.isSaving,
        state.isInviteBusy,
        state.isSyncing,
        state.isAuthenticated,
        state.syncProviders.length,
        remoteCredentials,
        state.localVaultPresent,
      );
    } catch (failure) {
      return storageErr(new NativeVaultStorageFailure(failure));
    }
    if (decision === VaultStorageSyncDecision.Skip)
      return storageOk(ProviderSyncOutcome.Skipped);
    if (decision === VaultStorageSyncDecision.SyncProviders) {
      const syncRequest: Parameters<typeof state.syncFromSyncProviders>[0] = {
        visibility: ProviderSyncVisibility.Quiet,
        freshness,
        trigger,
      };
      return state.syncFromSyncProviders(syncRequest);
    }
    if (
      decision !== VaultStorageSyncDecision.SyncFirstProviderUnauthenticated
    ) {
      const tokens = await state.ensureOAuthTokensFresh();
      if (tokens.isErr()) return storageErr(tokens.error);
      if (tokens.value instanceof VaultOperationStale)
        return storageOk(ProviderSyncOutcome.Skipped);
    }
    const diagnostics = new ProviderSyncFailures(
      (freshness === ProviderSyncFreshness.Scheduled && trigger) || "requested",
    );
    state.isSyncing = true;
    try {
      await PaintOpportunity.next();
      if (
        decision === VaultStorageSyncDecision.SyncFirstProviderUnauthenticated
      ) {
        const provider = state.syncProviders[0];
        if (!provider)
          return storageErr(
            new StorageOperationFailure(
              StorageOperationFailureKind.VaultSelectionFailed,
            ),
          );
        if (provider.provider.type === "local-folder") {
          const localSync: Parameters<
            ProviderSyncActions["syncLocalFolderProvider"]
          >[0] = { provider };
          const synchronized = await new ProviderSyncActions(
            state,
          ).syncLocalFolderProvider(localSync);
          if (synchronized.isErr())
            return storageErr(
              diagnostics.forRow($state.snapshot(provider))(synchronized.error),
            );
        } else {
          const connection = state.providerWasmArgs(provider);
          const applied = await this.synchronizeStorage(connection);
          if (applied.isErr())
            return storageErr(
              diagnostics.forConnection(connection)(applied.error),
            );
        }
      } else {
        const args = state.wasmStorageArgs();
        if (args.isErr()) return storageErr(args.error);
        const applied = await this.synchronizeStorage(args.value);
        if (applied.isErr())
          return storageErr(
            diagnostics.forConnection(args.value)(applied.error),
          );
      }
      // Join approval can synchronize the encrypted roster before a vault session exists.
      switch (state.isAuthenticated) {
        case false:
          state.markSynced(Date.now());
          return storageOk(ProviderSyncOutcome.Synced);
        case true:
          break;
      }
      const refreshed = await state.refreshSecretsFromSession();
      if (refreshed.isErr()) return storageErr(refreshed.error);
      state.markSynced(Date.now());
      return storageOk(ProviderSyncOutcome.Synced);
    } finally {
      state.isSyncing = false;
    }
  }

  private async synchronizeStorage(
    connection: NookStorageConnection,
  ): Promise<Result<VaultSyncApplicationOutcome, StorageOperationFailure>> {
    const state = this.state;
    const synchronized = await state.enqueueStorage(async () => {
      const manager = state.admitManager();
      if (manager.isErr()) return storageErr(manager.error);
      const synchronizationArgs: ConstructorParameters<
        typeof VaultStorageSynchronization
      >[0] = {
        manager: manager.value,
        connection,
      };
      return new VaultStorageSynchronization(synchronizationArgs).run();
    });
    if (synchronized.isErr()) return storageErr(synchronized.error);
    return state.applyVaultSyncResult(synchronized.value);
  }

  private clearDeviceRoster(): void {
    const state = this.state;
    for (const join of state.pendingJoins) join.free();
    for (const member of state.vaultMembers) member.free();
    state.pendingJoins = [];
    state.vaultMembers = [];
  }

  async manualSync(): Promise<VaultSynchronizationResult> {
    const state = this.state;
    const manager = state.admitManager();
    if (manager.isErr()) return storageErr(manager.error);
    if (state.isSyncing) return storageOk(ProviderSyncOutcome.Skipped);
    let hasTarget: boolean;
    try {
      hasTarget = state.clientPolicy.manual_sync_has_target(
        state.localVaultPresent,
        state.syncProviders.length,
      );
    } catch (failure) {
      return storageErr(new NativeVaultStorageFailure(failure));
    }
    if (!hasTarget) {
      this.clearDeviceRoster();
      return storageOk(ProviderSyncOutcome.Skipped);
    }
    state.isSyncing = true;
    try {
      await PaintOpportunity.next();
      const initialized = await state.initDeviceIdentity();
      if (initialized.isErr()) return storageErr(initialized.error);
      if (state.syncProviders.length === 0) {
        if (state.hasRemoteCredentials()) {
          // Hand the synchronization lease to the storage operation before awaiting it.
          state.isSyncing = false;
          return await state.syncFromStorage(ProviderSyncFreshness.Forced);
        }
        this.clearDeviceRoster();
        return storageOk(ProviderSyncOutcome.Skipped);
      }
      const batch: ProviderSyncBatch = {
        visibility: ProviderSyncVisibility.Visible,
        rosterRound: new ProviderRosterRound(state),
      };
      const synchronized = await this.synchronizeProviders(batch);
      if (synchronized.isErr()) return synchronized;
      if (!state.isAuthenticated) this.clearDeviceRoster();
      if (synchronized.value === ProviderSyncOutcome.Synced)
        state.markSynced(Date.now());
      return synchronized;
    } finally {
      state.isSyncing = false;
    }
  }

  async fanOutSyncToProviders({
    visibility,
  }: FanOutSyncExecution): Promise<VaultSynchronizationResult> {
    const state = this.state;
    const manager = state.admitManager();
    if (manager.isErr()) return storageErr(manager.error);
    if (!state.isAuthenticated || state.syncProviders.length === 0)
      return storageOk(ProviderSyncOutcome.Skipped);
    const run = state.fanOutSyncChain.then(() =>
      state.runFanOutSyncToProviders(visibility),
    );
    // The shared promise is only a completion barrier; each caller receives its own outcome.
    state.fanOutSyncChain = run.then(() => {});
    return run;
  }
}
