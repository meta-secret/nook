import { ProviderSyncFailures } from "$lib/vault/provider-sync-failure";
import { InitialProviderConnection } from "$lib/vault/action-contexts";
import { ProviderSyncActions } from "$lib/vault/provider-sync.svelte";
import { VaultOperationStale } from "$lib/runtime/vault-operation-stale";
import {
  NativeVaultStorageFailure,
  type VaultStorageFailure,
} from "$lib/runtime/storage-failure";
import { err as storageErr, ok as storageOk, type Result } from "neverthrow";
import { VaultChangeOutcome } from "$lib/vault/vault-change-outcome";

import { VaultRecoveryErrorKind } from "$app-wasm";
import type { NookStorageConnection } from "$app-wasm";
import { I18N_KEYS } from "../../../generated/i18n-keys";
import type { VaultState } from "$lib/vault.svelte";
import { VaultAccessStatus } from "$lib/nook";
import { browserLogRuntime } from "$lib/runtime/log";
import {
  JoinEnrollmentState,
  ProviderSyncFailureHandling,
  ProviderSyncFreshness,
  ProviderSyncVisibility,
  provider_connected_toast_key,
  provider_draft_kind,
  VaultConnectGateDecision,
  VaultConnectProbeDecision,
} from "$app-wasm";
import { SentinelUnlockActions } from "$lib/vault/sentinel-unlock";
import { LoginSetupKind } from "$lib/vault/state/provider.svelte";
import {
  VaultDiscoveryTimeout,
  type DiscoveryCompletion,
} from "$lib/vault/vault-discovery-timeout";

enum StorageConnectionKind {
  Configured = "configured",
  RemoteRecovery = "remote-recovery",
}

type StorageConnection =
  | { kind: StorageConnectionKind.Configured }
  | {
      kind: StorageConnectionKind.RemoteRecovery;
      args: NookStorageConnection;
    };

const log = browserLogRuntime.createLogger("connect");

type VaultDiscoveryTimeoutConfiguration = ConstructorParameters<
  typeof VaultDiscoveryTimeout
>[0];
type VaultDiscoveryTimeoutRequest = DiscoveryCompletion<
  VaultChangeOutcome,
  VaultStorageFailure
>;
type SentinelCeremonyRequest = Parameters<
  SentinelUnlockActions["surfaceSentinelCeremonyIfNeeded"]
>[0];

/** Owns browser orchestration for one connection context. */
export class VaultConnectionActions {
  constructor(private readonly state: VaultState) {}

  async loadDb() {
    const state = this.state;
    if (state.isInitializing) {
      state.errorMsg = state.t(I18N_KEYS.ErrorsEngineLoading);
      return;
    }

    if (!state.hasManager) {
      state.errorMsg = state.t(I18N_KEYS.ErrorsEngineUnavailable);
      return;
    }

    if (state.isVerifying) {
      state.errorMsg = state.t(I18N_KEYS.ErrorsConnectionInProgress);
      return;
    }

    state.errorMsg = "";
    state.dismissSuccess();
    state.isVerifying = true;
    try {
      const identityInitialization = await state.initDeviceIdentity();
      if (identityInitialization.isErr()) {
        state.errorMsg = state.t(identityInitialization.error.translationKey);
        return;
      }
      const refreshedTokens = await state.ensureOAuthTokensFresh();
      if (refreshedTokens.isErr()) {
        state.errorMsg = state.t(refreshedTokens.error.translationKey);
        return;
      }
      if (refreshedTokens.value instanceof VaultOperationStale) return;

      if (
        !state.isAuthenticated &&
        state.loginSetup.kind === LoginSetupKind.Active &&
        state.loginSetup.providerKind.type === "local-folder"
      ) {
        const saved = await state.ensureProviderSaved();
        if (saved.isErr()) {
          state.errorMsg = state.t(saved.error.translationKey);
          return;
        }
        const [provider = state.providers[state.providers.length - 1]] = [
          state.syncProviders[state.syncProviders.length - 1],
        ];
        if (provider?.provider.type === "local-folder") {
          const syncLocalFolderProviderArgs: Parameters<
            ProviderSyncActions["syncLocalFolderProvider"]
          >[0] = { provider };
          const localSync = await new ProviderSyncActions(
            state,
          ).syncLocalFolderProvider(syncLocalFolderProviderArgs);
          if (localSync.isErr()) {
            const failure = new ProviderSyncFailures("connect").forRow(
              provider,
            )(localSync.error);
            const report = failure.report(I18N_KEYS.AuthStorageSyncFailed);
            const warning: Parameters<typeof log.warnWithContext>[0] = {
              message: "local folder sync failed",
              serializedContext: JSON.stringify(report),
            };
            log.warnWithContext(warning);
            state.errorMsg = state.t(report.messageKey);
            return;
          }
        }
      }

      if (!state.isAuthenticated && state.syncProviders.length > 0) {
        const [syncProvider] = state.syncProviders;
        if (!syncProvider) return;
        const syncProviderRequest: Parameters<
          typeof state.syncProviderById
        >[0] = {
          providerId: syncProvider.id,
          // Unlock also comes through here. A local vault must finish its
          // original upload before polling can report a first checkpoint.
          ...(state.localVaultPresent
            ? {}
            : { initialConnection: InitialProviderConnection.Import }),
          visibility: ProviderSyncVisibility.Quiet,
          failureHandling: ProviderSyncFailureHandling.Capture,
        };
        const providerSync = await state.syncProviderById(syncProviderRequest);
        if (providerSync.isErr()) {
          state.errorMsg = state.t(providerSync.error.translationKey);
          return;
        }
      }

      const assessArgs = state.connectStorageArgs();
      if (assessArgs.isErr()) {
        state.errorMsg = state.t(assessArgs.error.translationKey);
        return;
      }
      const assessment = await state.assessVaultConnectStatus(assessArgs.value);
      if (assessment.isErr()) {
        state.errorMsg = state.t(assessment.error.translationKey);
        return;
      }
      let accessStatus = assessment.value;
      let storageConnection: StorageConnection = {
        kind: StorageConnectionKind.Configured,
      };
      log.debug("loadDb assess");

      // A joiner device keeps a pre-approval projection in the local cache
      // (join row, no auth envelope). Once the join is approved remotely, the
      // local cache is stale and keeps reporting join_pending/needs_enrollment
      // forever. The sync provider remote is authoritative for enrollment
      // state, so re-assess against it and connect there when it is ready.
      const probeDecision = state.clientPolicy.vault_connect_probe_decision(
        accessStatus,
        state.isAuthenticated,
        state.syncProviders.length,
      );
      if (
        probeDecision === VaultConnectProbeDecision.ReassessFirstSyncProvider
      ) {
        const [syncProvider] = state.syncProviders;
        if (!syncProvider) return;
        const providerArgs = state.providerWasmArgs(syncProvider);
        const remoteStatus = await state.assessVaultConnectStatus(providerArgs);
        log.debug("loadDb provider re-assess");
        if (remoteStatus.isErr()) {
          state.errorMsg = state.t(remoteStatus.error.translationKey);
          return;
        }
        if (remoteStatus.value === VaultAccessStatus.Ready) {
          accessStatus = VaultAccessStatus.Ready;
          storageConnection = {
            kind: StorageConnectionKind.RemoteRecovery,
            args: providerArgs,
          };
        }
      }

      const gateDecision =
        state.clientPolicy.vault_connect_gate_decision(accessStatus);
      if (gateDecision !== VaultConnectGateDecision.Connect) {
        const savedProvider = await state.ensureProviderSaved();
        if (savedProvider.isErr()) {
          state.errorMsg = state.t(savedProvider.error.translationKey);
          return;
        }
      }
      switch (gateDecision) {
        // The keyring in use has no key to this vault on this browser: it
        // opens from the keyring that holds it.
        case VaultConnectGateDecision.RequestEnrollment:
          state.joinEnrollmentPrompt = JoinEnrollmentState.NeedsRequest;
          state.errorMsg = state.t(I18N_KEYS.AuthStorageVaultNotInThisKeyring);
          state.startVaultSync();
          return;
        case VaultConnectGateDecision.AwaitJoinApproval:
          state.joinEnrollmentPrompt = JoinEnrollmentState.Pending;
          state.awaitingJoinApproval = true;
          state.errorMsg = state.t(I18N_KEYS.AuthStorageVaultNotInThisKeyring);
          state.startVaultSync();
          return;
        case VaultConnectGateDecision.Connect:
          break;
      }

      // Connecting opens the vault without decrypting its records; the first
      // page is read below.
      const connectVault = async (): Promise<
        Result<VaultChangeOutcome, VaultStorageFailure>
      > => {
        const connectArgs =
          storageConnection.kind === StorageConnectionKind.RemoteRecovery
            ? storageOk(storageConnection.args)
            : state.connectStorageArgs();
        if (connectArgs.isErr()) return storageErr(connectArgs.error);
        const admitted = state.admitManager();
        if (admitted.isErr()) return storageErr(admitted.error);
        const operation = (async () => {
          try {
            await admitted.value.connect(connectArgs.value);
            return storageOk(VaultChangeOutcome.Completed);
          } catch (nativeFailure) {
            return storageErr(new NativeVaultStorageFailure(nativeFailure));
          }
        })();
        const timeoutRequest: VaultDiscoveryTimeoutRequest = {
          operation,
          releaseLateValue: () => {},
        };
        const timeoutConfiguration: VaultDiscoveryTimeoutConfiguration = {
          timeoutMs: 30_000,
        };
        return new VaultDiscoveryTimeout(timeoutConfiguration).waitFor(
          timeoutRequest,
        );
      };
      const connected = await state.enqueueStorage(connectVault);
      if (connected.isErr()) {
        state.isAuthenticated = false;
        const ceremonyRequest: SentinelCeremonyRequest = {
          recoveryKind: connected.error.recoveryKind,
        };
        const surfaced = await new SentinelUnlockActions(
          state,
        ).surfaceSentinelCeremonyIfNeeded(ceremonyRequest);
        if (!surfaced) state.errorMsg = state.t(connected.error.translationKey);
        return;
      }
      const loadSecretPageArgs: Parameters<typeof state.loadSecretPage>[0] = {
        query: "",
        requestedOffset: 0,
      };
      const secretRefresh1 = await state.loadSecretPage(loadSecretPageArgs);
      if (secretRefresh1.isErr()) {
        state.errorMsg = state.t(secretRefresh1.error.translationKey);
        return;
      }
      if (secretRefresh1.value instanceof VaultOperationStale) return;
      // Load sync providers before unlocking the UI. Otherwise a fast local
      // edit (especially delete, which used to fire-and-forget fan-out) can run
      // while `syncProviders` is still empty and never push the event remotely.
      const savedProvider2 = await state.ensureProviderSaved();
      if (savedProvider2.isErr()) {
        state.errorMsg = state.t(savedProvider2.error.translationKey);
        return;
      }
      const providerLoadOptions: Parameters<typeof state.loadProviders>[0] = {
        ensureLocalRow: false,
      };
      const loadedProviders1 = await state.loadProviders(providerLoadOptions);
      if (loadedProviders1.isErr()) {
        state.errorMsg = state.t(loadedProviders1.error.translationKey);
        return;
      }
      const promoted = await state.promoteSessionVaultToLocalIfNeeded();
      if (promoted.isErr()) {
        state.errorMsg = state.t(promoted.error.translationKey);
        return;
      }
      const rosterRefresh1 = await state.hydrateMultiDeviceState();
      if (rosterRefresh1.isErr()) {
        state.errorMsg = state.t(rosterRefresh1.error.translationKey);
        return;
      }
      const unlocked = state.markVaultUnlocked();
      if (unlocked.isErr()) {
        state.errorMsg = state.t(unlocked.error.translationKey);
        return;
      }
      log.info("vault connected");
      state.showSuccess(
        state.t(
          provider_connected_toast_key(
            provider_draft_kind(state.providerDraft),
          ),
        ),
      );
    } catch (e) {
      state.isAuthenticated = false;
      const failure = new NativeVaultStorageFailure(e);
      const report = failure.report(I18N_KEYS.ErrorsVaultConnectionFailed);
      const warning: Parameters<typeof log.warnWithContext>[0] = {
        message: "loadDb failed",
        serializedContext: JSON.stringify(report),
      };
      log.warnWithContext(warning);
      if (
        await (() => {
          const surfaceSentinelCeremonyIfNeededArgs: Parameters<
            SentinelUnlockActions["surfaceSentinelCeremonyIfNeeded"]
          >[0] = {
            recoveryKind: failure.recoveryKind,
          };
          return new SentinelUnlockActions(
            state,
          ).surfaceSentinelCeremonyIfNeeded(
            surfaceSentinelCeremonyIfNeededArgs,
          );
        })()
      ) {
        const architecture = state.refreshVaultArchitectureFromManager();
        if (architecture.isErr()) {
          state.errorMsg = state.t(architecture.error.translationKey);
          return;
        }
        await new SentinelUnlockActions(state).refreshSentinelUnlockStatus();
        return;
      }
      if (
        failure.recoveryKind === VaultRecoveryErrorKind.SentinelCeremonyRequired
      ) {
        state.sentinelCeremonyPrompt = true;
        state.errorMsg = "";
        return;
      }
      state.errorMsg = state.t(report.messageKey);
    } finally {
      if (state.isAuthenticated) {
        const sessionEpoch = state.sessionEpoch;
        const synchronized = await state.syncFromStorage(
          ProviderSyncFreshness.Forced,
        );
        if (synchronized.isErr()) {
          const report = synchronized.error.report(
            I18N_KEYS.AuthStorageSyncFailed,
          );
          const warning: Parameters<typeof log.warnWithContext>[0] = {
            message: "post-login synchronization failed",
            serializedContext: JSON.stringify(report),
          };
          log.warnWithContext(warning);
          if (state.isAuthenticated && state.sessionEpoch === sessionEpoch)
            state.errorMsg = state.t(report.messageKey);
        }
        state.startIdleSessionTracking();
        state.startVaultSync();
      }
      state.isVerifying = false;
    }
  }
}
