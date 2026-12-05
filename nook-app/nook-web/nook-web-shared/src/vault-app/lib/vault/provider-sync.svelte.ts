import { VaultSyncTrigger } from "$lib/vault/sync-schedule";
import type { OAuthFailure } from "$lib/auth/oauth-failure";
import { err, ok, type Result } from "neverthrow";
import {
  VaultStorageFailure,
  VaultStorageFailureKind,
  NativeVaultStorageFailure,
} from "$lib/runtime/storage-failure";
import { ProviderFailureLogContext } from "$lib/vault/provider-failure-log-context";

/** Sync actions that snapshot reactive Svelte state at WASM boundaries. */
import type {
  ProviderSyncRequest,
  SyncActionsContext,
} from "$lib/vault/action-contexts";
import { browserLogRuntime } from "$lib/runtime/log";
import {
  VaultStorageSynchronization,
  type NookVaultSyncResult,
} from "$lib/nook";
import {
  NookManualProviderSyncState,
  NookProviderSyncRevision,
  ProviderSyncFailureHandling,
  ProviderSyncVisibility,
  read_local_vault_yaml,
} from "$app-wasm";
import type { StorageProvider } from "$lib/auth/providers";

const log = browserLogRuntime.createLogger("vault-sync");

interface LocalFolderProviderSync {
  readonly rosterRound?: ProviderSyncRequest["rosterRound"];
  readonly provider: StorageProvider;
}

interface ProviderSyncTimeoutRequest {
  readonly promise: Promise<Result<NookVaultSyncResult, VaultStorageFailure>>;
  readonly releaseLateValue: (result: NookVaultSyncResult) => void;
}

type ProviderSyncExecution = ProviderSyncRequest;

export enum ProviderSyncOutcome {
  Synced = "synced",
  Skipped = "skipped",
  FailureCaptured = "failure-captured",
}

export enum LocalFolderProviderSyncOutcome {
  Synchronized = "synchronized",
}

type ProviderFailurePresentation = {
  readonly provider: StorageProvider;
  readonly visibility: ProviderSyncVisibility;
  readonly failureHandling: ProviderSyncFailureHandling;
  readonly failure: VaultStorageFailure;
};

/** Owns provider synchronization and its visible or captured outcome. */
export class ProviderSyncActions {
  constructor(private readonly state: SyncActionsContext) {}

  async syncLocalFolderProvider({
    provider,
    rosterRound,
  }: LocalFolderProviderSync): Promise<
    Result<LocalFolderProviderSyncOutcome, VaultStorageFailure>
  > {
    const state = this.state;
    const localYaml = await state.enqueueStorage(async () => {
      if (rosterRound && !rosterRound.accepts(provider.id))
        return err(
          new VaultStorageFailure(VaultStorageFailureKind.GenerationChanged),
        );
      const admitted = state.admitManager();
      if (admitted.isErr()) return err(admitted.error);
      try {
        return ok(
          await admitted.value.sync_local_folder_provider_row_js(
            $state.snapshot(provider),
          ),
        );
      } catch (failure) {
        return err(new NativeVaultStorageFailure(failure));
      }
    });
    if (localYaml.isErr()) return err(localYaml.error);
    if (rosterRound && !rosterRound.accepts(provider.id))
      return err(
        new VaultStorageFailure(VaultStorageFailureKind.GenerationChanged),
      );
    if (localYaml.value.trim()) {
      const revision = NookProviderSyncRevision.untracked();
      const metadataRequest: Parameters<
        typeof state.updateProviderSyncMetadata
      >[0] = {
        providerId: provider.id,
        ...(rosterRound ? { rosterRound } : {}),
        yaml: localYaml.value,
        revision,
      };
      const metadata = await state.updateProviderSyncMetadata(metadataRequest);
      if (metadata.isErr()) return err(metadata.error);
    }
    return ok(LocalFolderProviderSyncOutcome.Synchronized);
  }

  private presentFailure({
    provider,
    visibility,
    failureHandling,
    failure,
  }: ProviderFailurePresentation): Result<
    ProviderSyncOutcome,
    VaultStorageFailure
  > {
    const state = this.state;
    const failureRequest: Parameters<typeof ProviderFailureLogContext.from>[0] =
      {
        provider_type: provider.provider.type,
        failure_kind: failure.kind,
        cause: failure.cause,
      };
    const failureContext = ProviderFailureLogContext.from(failureRequest);
    const warningContext: Parameters<typeof log.warnWithContext>[0] = {
      message: "provider synchronization failed",
      serializedContext: failureContext.serialize(),
    };
    log.warnWithContext(warningContext);
    if (visibility === ProviderSyncVisibility.Visible && !state.errorMsg)
      state.errorMsg = state.t(failure.translationKey);
    return failureHandling === ProviderSyncFailureHandling.Propagate
      ? err(failure)
      : ok(ProviderSyncOutcome.FailureCaptured);
  }

  async syncProviderById({
    trigger,
    initialConnection,
    rosterRound,
    providerId,
    visibility,
    failureHandling,
  }: ProviderSyncExecution): Promise<
    Result<ProviderSyncOutcome, VaultStorageFailure | OAuthFailure>
  > {
    const state = this.state;
    if (!state.hasManager)
      return err(
        new VaultStorageFailure(VaultStorageFailureKind.ManagerUnavailable),
      );
    if (state.isInviteBusy || state.isSaving)
      return ok(ProviderSyncOutcome.Skipped);
    const provider = state.providers.find((entry) => entry.id === providerId);
    if (!provider || provider.provider.type === "local")
      return ok(ProviderSyncOutcome.Skipped);
    if (
      state.manualProviderSync.state === NookManualProviderSyncState.Running &&
      state.manualProviderSync.providerId !== providerId
    )
      return ok(ProviderSyncOutcome.Skipped);
    const unconfirmed =
      provider.provider.type !== "local-folder" &&
      !initialConnection &&
      provider.syncCheckpoint?.state !== "synced";
    let rosterPulled = provider.provider.type === "local-folder";
    let unchanged = false;
    state.beginManualProviderSync(providerId);
    if (visibility === ProviderSyncVisibility.Visible) state.errorMsg = "";
    try {
      if (provider.provider.type === "local-folder") {
        const localSync: Parameters<typeof this.syncLocalFolderProvider>[0] = {
          provider,
          ...(rosterRound ? { rosterRound } : {}),
        };
        const synced = await this.syncLocalFolderProvider(localSync);
        if (synced.isErr()) {
          const failurePresentation: ProviderFailurePresentation = {
            provider,
            visibility,
            failureHandling,
            failure: synced.error,
          };
          return this.presentFailure(failurePresentation);
        }
      } else {
        const connection = state.providerWasmArgs(provider);
        const synced = await state.enqueueStorage<
          NookVaultSyncResult | ProviderSyncOutcome.Skipped
        >(async () => {
          if (rosterRound && !rosterRound.accepts(providerId))
            return ok(ProviderSyncOutcome.Skipped);
          const admitted = state.admitManager();
          if (admitted.isErr()) return err(admitted.error);
          if (
            trigger === VaultSyncTrigger.Resume &&
            rosterRound &&
            state.isAuthenticated &&
            visibility === ProviderSyncVisibility.Quiet &&
            !initialConnection &&
            !unconfirmed &&
            provider.provider.type === "s3"
          ) {
            // Only a definite negative can defer this additional wake.
            // Rust requests a full pull when the marker is unavailable.
            let defer: boolean;
            try {
              defer =
                admitted.value.event_log_mode() &&
                (await admitted.value.should_sync_vault_on_wake(connection)) ===
                  false;
            } catch (failure) {
              return err(new NativeVaultStorageFailure(failure));
            }
            if (!rosterRound.accepts(providerId))
              return ok(ProviderSyncOutcome.Skipped);
            if (defer) {
              rosterRound.deferWake(provider);
              return ok(ProviderSyncOutcome.Skipped);
            }
          }
          const synchronizationArgs: ConstructorParameters<
            typeof VaultStorageSynchronization
          >[0] = {
            manager: admitted.value,
            connection,
          };
          const timeoutRequest: ProviderSyncTimeoutRequest = {
            promise: new VaultStorageSynchronization(synchronizationArgs).run(),
            releaseLateValue: (result) => result.free(),
          };
          const result = await state.raceStorageTimeout(timeoutRequest);
          if (result.isOk() && rosterRound) {
            try {
              rosterPulled = admitted.value.event_log_mode();
            } catch (failure) {
              result.value.free();
              return err(new NativeVaultStorageFailure(failure));
            }
          }
          return result;
        });
        if (synced.isErr()) {
          const failurePresentation: ProviderFailurePresentation = {
            provider,
            visibility,
            failureHandling,
            failure: synced.error,
          };
          return this.presentFailure(failurePresentation);
        }
        if (synced.value === ProviderSyncOutcome.Skipped)
          return ok(ProviderSyncOutcome.Skipped);
        if (rosterRound && !rosterRound.accepts(providerId)) {
          synced.value.free();
          return ok(ProviderSyncOutcome.Skipped);
        }
        if (rosterRound) {
          try {
            unchanged = synced.value.changed === false;
          } catch (failure) {
            synced.value.free();
            return err(new NativeVaultStorageFailure(failure));
          }
        }
        const applied = state.applyVaultSyncResult(synced.value);
        if (applied.isErr()) {
          const failurePresentation: ProviderFailurePresentation = {
            provider,
            visibility,
            failureHandling,
            failure: applied.error,
          };
          return this.presentFailure(failurePresentation);
        }
      }
      if (rosterRound && !rosterRound.accepts(providerId))
        return ok(ProviderSyncOutcome.Skipped);
      if (state.isAuthenticated) {
        const secretRefresh1 = await state.refreshSecretsFromSession();
        if (secretRefresh1.isErr()) {
          return err(secretRefresh1.error);
        }
      }
      if (rosterRound && !rosterRound.accepts(providerId))
        return ok(ProviderSyncOutcome.Skipped);
      const conflicts = await state.refreshReplacementConflicts();
      if (conflicts.isErr()) {
        return err(conflicts.error);
      }
      if (state.isAuthenticated && !rosterRound) {
        const roster = await state.hydrateMultiDeviceState();
        if (roster.isErr()) return err(roster.error);
      }
      if (rosterRound && !rosterRound.accepts(providerId))
        return ok(ProviderSyncOutcome.Skipped);
      if (unconfirmed && state.isAuthenticated)
        return ok(ProviderSyncOutcome.Skipped);
      // Scheduled sync can successfully pull an empty event log after a
      // failed upload. Only a completed connection establishes this mount.
      if (provider.provider.type !== "local-folder" && !unconfirmed) {
        let yaml: string;
        try {
          yaml = await read_local_vault_yaml();
        } catch (failure) {
          const nativeFailure = new NativeVaultStorageFailure(failure);
          const failurePresentation: ProviderFailurePresentation = {
            provider,
            visibility,
            failureHandling,
            failure: nativeFailure,
          };
          return this.presentFailure(failurePresentation);
        }
        if (rosterRound && !rosterRound.accepts(providerId))
          return ok(ProviderSyncOutcome.Skipped);
        const metadataRequest: Parameters<
          typeof state.updateProviderSyncMetadata
        >[0] = {
          providerId,
          ...(rosterRound ? { rosterRound } : {}),
          yaml,
          revision: NookProviderSyncRevision.untracked(),
        };
        const metadata =
          await state.updateProviderSyncMetadata(metadataRequest);
        if (metadata.isErr()) {
          const failurePresentation: ProviderFailurePresentation = {
            provider,
            visibility,
            failureHandling,
            failure: metadata.error,
          };
          return this.presentFailure(failurePresentation);
        }
      }
      if (rosterPulled) rosterRound?.record(provider);
      if (unchanged) rosterRound?.recordUnchanged(provider);
      log.debug("provider sync finished");
      return ok(ProviderSyncOutcome.Synced);
    } finally {
      if (
        state.manualProviderSync.state ===
          NookManualProviderSyncState.Running &&
        state.manualProviderSync.providerId === providerId
      )
        state.clearSyncingProvider();
    }
  }
}
