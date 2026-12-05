import {
  LocaleCatalogSource,
  SavedAppLocaleKind,
  VaultLocaleActions,
} from "$lib/vault/locale";
import type { OAuthFailure } from "$lib/auth/oauth-failure";
import { NativeVaultStorageFailure } from "$lib/runtime/storage-failure";
import { err as storageErr, ok as storageOk, type Result } from "neverthrow";
import {
  VaultStorageFailure as StorageOperationFailure,
  VaultStorageFailureKind as StorageOperationFailureKind,
} from "$lib/runtime/storage-failure";
import { I18N_KEYS } from "../../../generated/i18n-keys";
import type { VaultState } from "$lib/vault.svelte";
import type { DeviceIdentityInitializationSnapshot } from "$lib/vault/action-contexts";
import { VaultManagerRuntime } from "$lib/nook";
import { browserLogRuntime } from "$lib/runtime/log";
import {
  DeviceMode,
  DeviceIdentityInitializationMode,
  DeviceProtectionDeviceModeState,
  DeviceProtectionStatus,
  JoinEnrollmentState,
  NookActiveVaultSelectionState,
  configured_vault_application,
  has_active_local_vault,
  set_active_vault,
  type NookVaultManager,
} from "$app-wasm";
import {
  unlockDeviceProtection,
  type PasskeyCeremonyFailure,
} from "$lib/auth/passkey-device-protection";
import * as sentinelGenesisActions from "$lib/vault/sentinel-genesis";
import {
  ActiveVaultKind,
  LoginSetupKind,
  LocalVaultCatalogKind,
} from "$lib/vault/state/provider.svelte";
import {
  EnrollmentLinkKind,
  VaultInitializationKind,
} from "$lib/vault/state/lifecycle.svelte";

const log = browserLogRuntime.createLogger("vault-lifecycle");

type DeviceIdentityInitialization = {
  readonly mode: DeviceIdentityInitializationMode;
};

enum DeviceInitializationCompletionOutcome {
  Completed,
}

enum DeviceIdentityAuthorizationState {
  NotStarted,
  PasskeyUnlocked,
}

type DeviceInitializationContinuationRequest = {
  readonly state: VaultState;
  readonly manager: NookVaultManager;
};

export type E2eAutoAuthorizationPolicy = {
  readonly e2eExposeVault: boolean;
  readonly manualPasskey: boolean;
  readonly sessionLocked: boolean;
};

export function shouldAutoAuthorizeE2e(
  policy: E2eAutoAuthorizationPolicy,
): boolean {
  return (
    policy.e2eExposeVault && !policy.manualPasskey && !policy.sessionLocked
  );
}

/** Owns browser orchestration for one lifecycle context. */
export class VaultInitializationActions {
  constructor(private readonly state: VaultState) {}

  async initOnce(): Promise<void> {
    const state = this.state;
    log.info("app init started");
    state.isInitializing = true;
    let deviceIdentityAuthorization =
      DeviceIdentityAuthorizationState.NotStarted;
    if (!state.isVerifying) state.errorMsg = "";
    try {
      try {
        const savedLocale = new VaultLocaleActions(state).savedAppLocale();
        if (savedLocale.isErr()) {
          state.errorMsg = state.t(savedLocale.error.translationKey);
          return;
        }
        const localeState = savedLocale.value;
        const browserLocale = state.browserLocale.app_locale();
        const locale =
          localeState.kind === SavedAppLocaleKind.Supported
            ? localeState.locale
            : browserLocale;
        const initialLocaleArgs: Parameters<typeof state.updateLocale>[0] = {
          newLocale: locale,
          catalogSource: LocaleCatalogSource.Bundled,
        };
        const initialLocale = await state.updateLocale(initialLocaleArgs);
        if (initialLocale.isErr()) {
          state.errorMsg = state.t(initialLocale.error.translationKey);
          return;
        }
        const catalogRefresh1 = await state.refreshLocalVaultCatalog();
        if (catalogRefresh1.isErr()) {
          state.errorMsg = state.t(catalogRefresh1.error.translationKey);
          return;
        }
        const manager = await new VaultManagerRuntime().open();
        if (manager.isErr()) {
          state.deviceProtectionStatus = DeviceProtectionStatus.Error;
          state.errorMsg = state.t(I18N_KEYS.ErrorsEngineUnavailable);
          return;
        }
        state.openManager(manager.value);
        const configuredApplication = configured_vault_application();
        if (manager.value.vaultApplication !== configuredApplication) {
          const tArgs: Parameters<typeof state.t>[0] = {
            key: I18N_KEYS.AppCapabilityMismatch,
            replacements: {
              app: String(configuredApplication),
              wasm: String(manager.value.vaultApplication),
            },
          };
          state.errorMsg = state.t(tArgs);
          state.deviceProtectionStatus = DeviceProtectionStatus.Error;
          return;
        }
        const updateLocaleArgs: Parameters<typeof state.updateLocale>[0] = {
          newLocale: locale,
          catalogSource: LocaleCatalogSource.Engine,
        };
        const updatedLocale = await state.updateLocale(updateLocaleArgs);
        if (updatedLocale.isErr()) {
          state.errorMsg = state.t(updatedLocale.error.translationKey);
          return;
        }
        const protectionStatus = await state.enqueueStorage(async () => {
          const admitted = state.admitManager();
          if (admitted.isErr()) return storageErr(admitted.error);
          try {
            return storageOk(await admitted.value.device_protection_status());
          } catch (failure) {
            return storageErr(new NativeVaultStorageFailure(failure));
          }
        });
        if (protectionStatus.isErr()) {
          state.deviceProtectionStatus = DeviceProtectionStatus.Error;
          state.errorMsg = state.t(protectionStatus.error.translationKey);
          return;
        }
        state.deviceProtectionStatus = protectionStatus.value;
        const protectionMode = await state.enqueueStorage(async () => {
          const admitted = state.admitManager();
          if (admitted.isErr()) return storageErr(admitted.error);
          try {
            return storageOk(
              await admitted.value.device_protection_device_mode(),
            );
          } catch (failure) {
            return storageErr(new NativeVaultStorageFailure(failure));
          }
        });
        if (protectionMode.isErr()) {
          state.errorMsg = state.t(protectionMode.error.translationKey);
          return;
        }
        const persistedDeviceMode = protectionMode.value;
        if (persistedDeviceMode === DeviceProtectionDeviceModeState.Standard) {
          state.draftDeviceMode = DeviceMode.Standard;
        } else if (
          persistedDeviceMode === DeviceProtectionDeviceModeState.AntiHacker
        ) {
          state.draftDeviceMode = DeviceMode.AntiHacker;
        }
        if (state.deviceProtectionStatus === DeviceProtectionStatus.Pin) {
          state.deviceProtectionLockedStatus = DeviceProtectionStatus.Pin;
        } else if (
          state.deviceProtectionStatus === DeviceProtectionStatus.Passkey
        ) {
          state.deviceProtectionLockedStatus = DeviceProtectionStatus.Passkey;
        }

        const autoAuthorizeE2ePolicy: E2eAutoAuthorizationPolicy = {
          e2eExposeVault: state.runtimeConfig.e2eExposeVault,
          manualPasskey:
            localStorage.getItem("nook_e2e_manual_passkey") === "true",
          sessionLocked:
            typeof window === "object" &&
            (window.sessionStorage.getItem("nook_vault_session_locked") ===
              "1" ||
              window.sessionStorage.getItem("nook_vault_session_locked") ===
                "true"),
        };
        const autoAuthorizeE2e = shouldAutoAuthorizeE2e(autoAuthorizeE2ePolicy);
        if (!state.deviceProtectionReady && autoAuthorizeE2e) {
          if (state.deviceProtectionStatus === DeviceProtectionStatus.Passkey) {
            const authorization = await state.enqueueStorage(
              async (): Promise<
                Result<
                  DeviceIdentityAuthorizationState,
                  PasskeyCeremonyFailure | StorageOperationFailure
                >
              > => {
                const manager = state.admitManager();
                if (manager.isErr()) return storageErr(manager.error);
                return (await unlockDeviceProtection(manager.value)).map(
                  () => DeviceIdentityAuthorizationState.PasskeyUnlocked,
                );
              },
            );
            if (authorization.isErr()) {
              state.errorMsg = state.t(authorization.error.translationKey);
              return;
            }
            deviceIdentityAuthorization = authorization.value;
            state.deviceAuthorizationInProgress = true;
          }
          // A browser with no key yet makes it in first run's passkey step,
          // as it does outside e2e; it never gets one before that step.
        }

        if (
          !state.deviceProtectionReady &&
          deviceIdentityAuthorization ===
            DeviceIdentityAuthorizationState.NotStarted
        ) {
          const enrollment = state.enrollmentLinkState;
          if (enrollment.kind === EnrollmentLinkKind.Pending) {
            state.clearPendingEnrollmentFromUrl();
            state.prefillEnrollmentCode = enrollment.payload;
            state.enrollmentFromUrlPending = true;
          }
          // Do not create a new app key merely because this browser still has a
          // local vault: that key has not been granted membership.
          if (state.localVaultPresent) {
            state.useThisBrowser();
            await state.prepareLocalLogin();
            return;
          }
          if (state.localVaults.length === 0) {
            state.initializePristineDeviceProviders();
          }
          return;
        }
        const continued = await this.continueInitializationAfterDeviceUnlock();
        if (continued.isErr()) {
          if (
            deviceIdentityAuthorization !==
            DeviceIdentityAuthorizationState.NotStarted
          ) {
            const locked = await state.lockDeviceProtection();
            if (locked.isErr()) {
              state.errorMsg = state.t(locked.error.translationKey);
              return;
            }
          }
          state.errorMsg = state.t(continued.error.translationKey);
          return;
        }
        state.deviceProtectionStatus = DeviceProtectionStatus.Unlocked;
      } finally {
        state.deviceAuthorizationInProgress = false;
        state.isInitializing = false;
      }
      const continuation = DeviceInitializationContinuation.admit(state);
      if (continuation.isErr()) {
        state.errorMsg = state.t(continuation.error.translationKey);
        return;
      }
      const completed = await continuation.value.complete();
      if (completed.isErr()) {
        if (
          deviceIdentityAuthorization !==
          DeviceIdentityAuthorizationState.NotStarted
        ) {
          const locked = await state.lockDeviceProtection();
          if (locked.isErr()) {
            state.errorMsg = state.t(locked.error.translationKey);
            return;
          }
        }
        state.errorMsg = state.t(completed.error.translationKey);
      }
    } catch (error) {
      if (
        state.deviceProtectionStatus === DeviceProtectionStatus.Unlocked ||
        deviceIdentityAuthorization !==
          DeviceIdentityAuthorizationState.NotStarted
      ) {
        void state.lockDeviceProtection().then((locked) => {
          if (locked.isErr())
            state.errorMsg = state.t(locked.error.translationKey);
        });
      }
      state.deviceProtectionStatus =
        state.deviceProtectionStatus === DeviceProtectionStatus.Loading
          ? DeviceProtectionStatus.Error
          : state.deviceProtectionStatus;
      state.errorMsg =
        error instanceof Error
          ? error.message
          : "Failed to initialize Nook Session Manager.";
      return;
    }
  }

  /** Finish initializing after the device identity unlocked. */
  async continueInitializationAfterDeviceUnlock(): Promise<
    Result<
      DeviceIdentityInitializationSnapshot,
      StorageOperationFailure | OAuthFailure
    >
  > {
    const continuation = DeviceInitializationContinuation.admit(this.state);
    if (continuation.isErr()) return storageErr(continuation.error);
    const initialized = await continuation.value.continue();
    if (initialized.isErr()) return storageErr(initialized.error);
    if (!this.state.isInitializing) {
      const completed = await continuation.value.complete();
      if (completed.isErr()) return storageErr(completed.error);
    }
    return initialized;
  }

  async initDeviceIdentity({
    mode,
  }: DeviceIdentityInitialization): Promise<
    Result<DeviceIdentityInitializationSnapshot, StorageOperationFailure>
  > {
    const state = this.state;
    if (
      !state.hasManager ||
      (!state.deviceProtectionReady &&
        !state.deviceAuthorizationInProgress &&
        mode !== DeviceIdentityInitializationMode.AllowPendingAuthorization)
    ) {
      return storageErr(
        new StorageOperationFailure(
          StorageOperationFailureKind.DeviceAuthorizationRequired,
        ),
      );
    }
    const identity = await state.enqueueStorage(() => {
      const admitted = state.admitManager();
      if (admitted.isErr()) return storageErr(admitted.error);
      try {
        const snapshot: DeviceIdentityInitializationSnapshot = {
          deviceId: admitted.value.device_id,
          devicePublicKey: admitted.value.device_public_key,
        };
        return storageOk(snapshot);
      } catch (failure) {
        return storageErr(new NativeVaultStorageFailure(failure));
      }
    });
    if (identity.isErr()) return storageErr(identity.error);
    state.deviceId = identity.value.deviceId;
    state.devicePublicKey = identity.value.devicePublicKey;
    return storageOk(identity.value);
  }

  async init() {
    const state = this.state;
    const initialization = state.vaultInitialization;
    if (initialization.kind === VaultInitializationKind.Initializing) {
      return initialization.completion;
    }
    const completion = state.initOnce();
    state.beginInitialization(completion);
    return completion;
  }
}

/** Browser continuation is admitted only after the existing device-authorization transition. */
class DeviceInitializationContinuation {
  private readonly state: VaultState;
  private readonly manager: NookVaultManager;

  private constructor(request: DeviceInitializationContinuationRequest) {
    this.state = request.state;
    this.manager = request.manager;
  }
  static admit(
    state: VaultState,
  ): Result<DeviceInitializationContinuation, StorageOperationFailure> {
    const manager = state.admitManager();
    if (manager.isErr()) return storageErr(manager.error);
    if (!state.deviceProtectionReady && !state.deviceAuthorizationInProgress)
      return storageErr(
        new StorageOperationFailure(
          StorageOperationFailureKind.DeviceAuthorizationRequired,
        ),
      );
    const request: DeviceInitializationContinuationRequest = {
      state,
      manager: manager.value,
    };
    return storageOk(new DeviceInitializationContinuation(request));
  }
  private async initializeCurrentDeviceIdentity(): Promise<
    Result<DeviceIdentityInitializationSnapshot, StorageOperationFailure>
  > {
    const manager = this.state.admitManager();
    if (manager.isErr()) return storageErr(manager.error);
    if (
      manager.value !== this.manager ||
      (!this.state.deviceProtectionReady &&
        !this.state.deviceAuthorizationInProgress)
    )
      return storageErr(
        new StorageOperationFailure(
          StorageOperationFailureKind.DeviceAuthorizationRequired,
        ),
      );
    const initialization: DeviceIdentityInitialization = {
      mode: DeviceIdentityInitializationMode.AllowPendingAuthorization,
    };
    return new VaultInitializationActions(this.state).initDeviceIdentity(
      initialization,
    );
  }
  private get resumingLocalVault(): boolean {
    const state = this.state;
    return (
      state.localVaultCatalog.kind === LocalVaultCatalogKind.Available &&
      !state.isAuthenticated &&
      !state.addProviderOpen &&
      state.loginSetup.kind === LoginSetupKind.Inactive &&
      state.enrollmentLinkState.kind === EnrollmentLinkKind.Absent &&
      state.joinEnrollmentPrompt === JoinEnrollmentState.None &&
      !state.awaitingJoinApproval
    );
  }

  async continue(): Promise<
    Result<
      DeviceIdentityInitializationSnapshot,
      StorageOperationFailure | OAuthFailure
    >
  > {
    const state = this.state;
    const epoch = state.sessionEpoch;
    const initialized = await this.initializeCurrentDeviceIdentity();
    if (initialized.isErr()) return storageErr(initialized.error);
    const pending = await state.enqueueStorage(async () => {
      const admittedManager = state.admitManager();
      if (admittedManager.isErr()) return storageErr(admittedManager.error);
      try {
        return storageOk(
          await admittedManager.value.has_pending_sentinel_genesis_finalization(),
        );
      } catch (nativeFailure) {
        return storageErr(new NativeVaultStorageFailure(nativeFailure));
      }
    });
    if (pending.isErr()) return storageErr(pending.error);
    if (pending.value) {
      const rawResult = await state.enqueueStorage(async () => {
        const admittedManager = state.admitManager();
        if (admittedManager.isErr()) return storageErr(admittedManager.error);
        try {
          return storageOk(
            await admittedManager.value.resume_pending_sentinel_genesis_finalization(),
          );
        } catch (nativeFailure) {
          return storageErr(new NativeVaultStorageFailure(nativeFailure));
        }
      });
      if (rawResult.isErr()) return storageErr(rawResult.error);
      const applyFinalizeResultArgs: Parameters<
        sentinelGenesisActions.SentinelGenesisActions["applyFinalizeResult"]
      >[0] = { result: rawResult.value };
      new sentinelGenesisActions.SentinelGenesisActions(
        state,
      ).applyFinalizeResult(applyFinalizeResultArgs);
    }
    const loadProvidersArgs2: Parameters<typeof state.loadProviders>[0] = {
      ensureLocalRow: true,
    };
    const loadedProviders2 = await state.loadProviders(loadProvidersArgs2);
    if (loadedProviders2.isErr()) return storageErr(loadedProviders2.error);
    const catalogRefresh3 = await state.refreshLocalVaultCatalog();
    if (catalogRefresh3.isErr()) {
      return storageErr(catalogRefresh3.error);
    }
    // The catalog already read the active local selection. Never overwrite it
    // with an auth snapshot or the first row before Rust verifies its grant.
    const selected = state.activeVault;
    if (!pending.value && this.resumingLocalVault) {
      if (!state.localVaultPresent) {
        state.clearActiveVaultStore();
      } else if (selected.kind === ActiveVaultKind.Open) {
        const current = (): boolean => {
          const admitted = state.admitManager();
          return (
            admitted.isOk() &&
            admitted.value === this.manager &&
            state.sessionEpoch === epoch &&
            state.activeVault === selected &&
            state.localVaultPresent &&
            this.resumingLocalVault &&
            !state.localDataDeletionStarted &&
            (state.deviceProtectionReady || state.deviceAuthorizationInProgress)
          );
        };
        const stale = () =>
          new StorageOperationFailure(
            StorageOperationFailureKind.GenerationChanged,
          );
        const restored = await state.enqueueStorage(async () => {
          if (!current()) return storageErr(stale());
          try {
            return storageOk(
              await this.manager.restore_active_vault_session(selected.storeId),
            );
          } catch (failure) {
            return storageErr(new NativeVaultStorageFailure(failure));
          }
        });
        if (restored.isErr()) return storageErr(restored.error);
        if (!current()) return storageErr(stale());
        if (restored.value !== NookActiveVaultSelectionState.Selected) {
          state.clearActiveVaultStore();
        } else {
          const persisted = await state.syncActiveVaultStoreIdToAuth();
          if (persisted.isErr()) return storageErr(persisted.error);
        }
      }
      state.useThisBrowser();
      return storageOk(initialized.value);
    }
    if (
      state.activeVault.kind === ActiveVaultKind.Closed &&
      state.localVaultCatalog.kind === LocalVaultCatalogKind.Available
    ) {
      state.openActiveVault(state.localVaultCatalog.first.storeId);
    }
    if (state.activeVault.kind === ActiveVaultKind.Open) {
      try {
        await set_active_vault(state.activeVault.storeId);
      } catch (failure) {
        return storageErr(new NativeVaultStorageFailure(failure));
      }
      const activeVaultPersistence = await state.syncActiveVaultStoreIdToAuth();
      if (activeVaultPersistence.isErr()) {
        return storageErr(activeVaultPersistence.error);
      }
    }
    try {
      state.localVaultPresent = await has_active_local_vault();
    } catch (failure) {
      return storageErr(new NativeVaultStorageFailure(failure));
    }
    if (state.localVaultPresent) {
      state.useThisBrowser();
    } else {
      state.applyActiveProviderCredentials();
    }
    return storageOk(initialized.value);
  }

  async complete(): Promise<
    Result<
      DeviceInitializationCompletionOutcome,
      StorageOperationFailure | OAuthFailure
    >
  > {
    const state = this.state;
    const hasPendingEnrollment =
      state.enrollmentLinkState.kind === EnrollmentLinkKind.Pending;
    if (
      !hasPendingEnrollment &&
      this.resumingLocalVault &&
      !state.hasActiveVaultStore
    ) {
      return storageOk(DeviceInitializationCompletionOutcome.Completed);
    }
    const autoUnlock = !hasPendingEnrollment && state.shouldAutoUnlock();
    if (autoUnlock) {
      await state.loadDb();
    } else if (!hasPendingEnrollment) {
      // Enrollment owns its first device/provider sync after the invite admits
      // this browser to the vault; no roster authority exists before that step.
      // Selecting a vault replaces the session captured by this initial
      // provider read. Keep the login controls gated until it settles.
      state.isInitializing = true;
      try {
        const devices = await state.refreshDeviceState();
        if (devices.isErr()) return storageErr(devices.error);
      } finally {
        state.isInitializing = false;
      }
    }

    const enrollment = state.enrollmentLinkState;
    if (enrollment.kind === EnrollmentLinkKind.Pending) {
      state.clearPendingEnrollmentFromUrl();
      state.prefillEnrollmentCode = enrollment.payload;
      state.enrollmentFromUrlPending = true;
    }
    if (state.isAuthenticated) {
      const localSaveSync = await state.runFanOutSyncAfterLocalSave();
      if (localSaveSync.isErr()) return storageErr(localSaveSync.error);
      state.startVaultSync();
    }
    log.info("app init finished");
    return storageOk(DeviceInitializationCompletionOutcome.Completed);
  }
}
