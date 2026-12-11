import type { FailureReport, MessageKey, NookVaultManager } from "$app-wasm";
import type { OAuthFailure } from "$lib/auth/oauth-failure";
import {
  NativeVaultStorageFailure,
  OperationFailure,
} from "$lib/runtime/storage-failure";
import { err as storageErr, ok as storageOk, type Result } from "neverthrow";
import type { VaultStorageFailure as StorageOperationFailure } from "$lib/runtime/storage-failure";
import { I18N_KEYS } from "../../../generated/i18n-keys";

/** Device-protection actions that snapshot reactive state for persistence. */
import {
  PasskeyCeremonyFailure,
  PasskeyDeviceProtection,
  type DeviceProtectionSetup,
} from "$lib/auth/passkey-device-protection";
import { activeVaultScope, unselectedVaultScope } from "$lib/auth/providers";
import { browserLogRuntime } from "$lib/runtime/log";
import { browserDataLifecycle } from "$lib/runtime/browser-data";
import type { DeviceMode } from "$lib/vault/architecture-model";
import type { VaultState } from "$lib/vault.svelte";
import { ActiveVaultKind } from "$lib/vault/state/provider.svelte";
import {
  DeviceProtectionStatus,
  providers_visible_while_device_locked,
  set_vault_session_locked,
} from "$app-wasm";

const log = browserLogRuntime.createLogger("vault-device-protection");

interface AuthorizedDeviceInitialization {
  readonly mode: DeviceProtectionStatus;
  readonly initializeSession: boolean;
}

interface FailedDeviceAuthorization {
  readonly deviceIdentityUnlocked: boolean;
}

type ExistingPasskeyOperation = keyof Pick<
  PasskeyDeviceProtection,
  "protectInvited" | "recover"
>;

class DeviceProtectionDiagnostics {
  static warn(report: FailureReport): MessageKey {
    const context: Parameters<typeof log.warnWithContext>[0] = {
      message: "device protection failed",
      serializedContext: JSON.stringify(report),
    };
    log.warnWithContext(context);
    return report.messageKey;
  }

  static caught(cause: unknown): OperationFailure {
    switch (true) {
      case cause instanceof OperationFailure:
        return cause;
      default:
        return OperationFailure.caught(cause);
    }
  }
}

interface VaultDeviceProtectionSetupRequest {
  readonly passkeyLabel: string;
  readonly deviceMode: DeviceMode;
  readonly initializeSession: boolean;
}

interface PinDeviceProtectionSetupRequest {
  readonly pin: string;
  readonly confirmPin: string;
  readonly initializeSession: boolean;
}

interface PinDeviceProtectionUnlockRequest {
  readonly pin: string;
  readonly initializeSession: boolean;
}

interface DeviceProtectionUnlockRequest {
  readonly initializeSession: boolean;
}

type DeviceProtectionRecoveryManager = Pick<
  NookVaultManager,
  | "local_identity_recovery_app_id"
  | "reset_device_protection_for_recovery"
  | "device_protection_status"
>;

type DeviceProtectionRecoveryState = Pick<
  VaultState,
  | "hasManager"
  | "isVerifying"
  | "errorMsg"
  | "deviceProtectionStatus"
  | "deviceProtectionLockedStatus"
  | "deviceId"
  | "devicePublicKey"
  | "providers"
  | "providersLoaded"
  | "forgetDraftCredentials"
  | "useThisBrowser"
  | "enqueueExclusiveStorage"
  | "adoptLocalDataStorageGeneration"
  | "clearUnlockedSession"
  | "dismissSuccess"
  | "showSuccess"
  | "t"
> & {
  admitManager: () => Result<
    DeviceProtectionRecoveryManager,
    StorageOperationFailure
  >;
};

export type DeviceProtectionRecoveryRequest = {
  expectedAppId: string;
};

type PersistedProtectionStatusRequest = {
  readonly status: DeviceProtectionStatus;
};

export enum DeviceProtectionActionOutcome {
  Ready = "ready",
  Incomplete = "incomplete",
  /** Looking for an existing passkey ended without one: the browser closed
   * its prompt or had nothing to offer. WebAuthn never proves that no
   * passkey exists, so the host decides what follows. */
  PasskeyNotAllowed = "passkey-not-allowed",
}

export enum DeviceProtectionLockOutcome {
  Locked = "locked",
}

enum AuthorizedDeviceInitializationOutcome {
  Initialized = "initialized",
}

enum DeviceProtectionCeremonyOutcome {
  Authorized = "authorized",
}

enum DeviceIdentityAuthorizationOutcome {
  Authorized = "authorized",
}

enum PersistedProtectionStatusRefreshOutcome {
  Refreshed = "refreshed",
}

export class DeviceProtectionActions {
  constructor(private readonly state: VaultState) {}

  async lockDeviceProtection(): Promise<
    Result<DeviceProtectionLockOutcome, StorageOperationFailure>
  > {
    const state = this.state;
    // Fold the old panel once. A person can reopen it on the locked card
    // while the engine finishes an operation and retries the native lock.
    state.vaultPanelStoreId = "";
    this.publishLockedDevice();
    state.forgetDraftCredentials();
    if (state.localVaultPresent) state.useThisBrowser();

    // Dispose native authority synchronously, before any queued or asynchronous work.
    let locked: Result<DeviceProtectionLockOutcome, StorageOperationFailure> =
      storageOk(DeviceProtectionLockOutcome.Locked);
    if (state.hasManager) {
      const manager = state.admitManager();
      if (manager.isErr()) locked = storageErr(manager.error);
      else {
        try {
          manager.value.lock_device_identity();
        } catch {
          // An engine call still in flight holds the identity; lock it as
          // soon as that call settles rather than leaving it unlocked.
          await state.waitForStorageChain();
          this.publishLockedDevice();
          try {
            manager.value.lock_device_identity();
          } catch (failure) {
            locked = storageErr(new NativeVaultStorageFailure(failure));
          }
        }
      }
    }
    const providerSnapshot: Parameters<
      typeof providers_visible_while_device_locked
    >[0] = {
      providers: state.providers,
      activeVaultStoreId:
        state.activeVault.kind === ActiveVaultKind.Open
          ? activeVaultScope(state.activeVault.storeId)
          : unselectedVaultScope(),
    };
    const snapshot = $state.snapshot(providerSnapshot);
    // Publication stays denied even if the native visibility projection fails.
    state.providers = [];
    state.providersLoaded = false;
    try {
      state.providers =
        providers_visible_while_device_locked(snapshot).providers;
      state.providersLoaded = state.providers.length > 0;
    } catch (failure) {
      return locked.isErr()
        ? locked
        : storageErr(new NativeVaultStorageFailure(failure));
    }
    return locked;
  }

  private publishLockedDevice(): void {
    const state = this.state;
    state.deviceProtectionStatus = state.deviceProtectionLockedStatus;
    state.deviceAuthorizationInProgress = false;
    state.deviceId = "";
    state.devicePublicKey = "";
  }

  private async finishAuthorizedInitialization({
    mode,
    initializeSession,
  }: AuthorizedDeviceInitialization): Promise<
    Result<
      AuthorizedDeviceInitializationOutcome,
      StorageOperationFailure | OAuthFailure
    >
  > {
    const state = this.state;
    state.deviceAuthorizationInProgress = true;
    state.deviceProtectionLockedStatus = mode;
    if (initializeSession) {
      const initialized = await state.continueInitializationAfterDeviceUnlock();
      if (initialized.isErr()) return storageErr(initialized.error);
    } else {
      const manager = state.admitManager();
      if (manager.isErr()) return storageErr(manager.error);
      try {
        state.deviceId = manager.value.device_id;
        state.devicePublicKey = manager.value.device_public_key;
      } catch (failure) {
        return storageErr(new NativeVaultStorageFailure(failure));
      }
    }
    state.deviceProtectionStatus = DeviceProtectionStatus.Unlocked;
    // The identity is open again, so an idle expiry no longer applies.
    state.sessionExpiredByIdle = false;
    return storageOk(AuthorizedDeviceInitializationOutcome.Initialized);
  }

  private lockFailedAuthorization({
    deviceIdentityUnlocked,
  }: FailedDeviceAuthorization): void {
    const state = this.state;
    if (
      state.deviceProtectionStatus === DeviceProtectionStatus.Unlocked ||
      deviceIdentityUnlocked
    ) {
      void state.lockDeviceProtection().then((locked) => {
        if (locked.isErr())
          state.errorMsg = state.t(locked.error.translationKey);
      });
    }
  }

  private presentFailure(report: FailureReport): void {
    this.state.errorMsg = this.state.t(
      DeviceProtectionDiagnostics.warn(report),
    );
  }

  async setupDeviceProtection({
    passkeyLabel,
    deviceMode,
    initializeSession,
  }: VaultDeviceProtectionSetupRequest): Promise<DeviceProtectionActionOutcome> {
    const state = this.state;
    if (!state.hasManager || state.isVerifying)
      return DeviceProtectionActionOutcome.Incomplete;
    state.isVerifying = true;
    state.errorMsg = "";
    let deviceIdentityUnlocked = false;
    try {
      const localizedPasskeyLabel =
        passkeyLabel.trim() ||
        state.t(I18N_KEYS.DeviceProtectionPasskeyDefaultLabel);
      const ceremony = await state.enqueueStorage(
        async (): Promise<
          Result<
            DeviceProtectionCeremonyOutcome,
            PasskeyCeremonyFailure | StorageOperationFailure
          >
        > => {
          const manager = state.admitManager();
          if (manager.isErr()) return storageErr(manager.error);
          const protectionRequest: DeviceProtectionSetup = {
            passkeyLabel: localizedPasskeyLabel,
            deviceMode,
          };
          const protection = await new PasskeyDeviceProtection(
            manager.value,
          ).setup(protectionRequest);
          return protection.map(
            () => DeviceProtectionCeremonyOutcome.Authorized,
          );
        },
      );
      if (ceremony.isErr()) {
        this.presentCeremonyFailure(ceremony.error);
        return DeviceProtectionActionOutcome.Incomplete;
      }
      deviceIdentityUnlocked = true;
      const finishAuthorizedInitializationArgs: Parameters<
        DeviceProtectionActions["finishAuthorizedInitialization"]
      >[0] = { mode: DeviceProtectionStatus.Passkey, initializeSession };
      const initialized = await this.finishAuthorizedInitialization(
        finishAuthorizedInitializationArgs,
      );
      if (initialized.isErr()) {
        const failedAuthorization: FailedDeviceAuthorization = {
          deviceIdentityUnlocked,
        };
        this.lockFailedAuthorization(failedAuthorization);
        this.presentFailure(
          initialized.error.report(initialized.error.translationKey),
        );
        return DeviceProtectionActionOutcome.Incomplete;
      }
      return DeviceProtectionActionOutcome.Ready;
    } catch (error) {
      if (initializeSession) {
        const failedAuthorization: FailedDeviceAuthorization = {
          deviceIdentityUnlocked,
        };
        this.lockFailedAuthorization(failedAuthorization);
      }
      this.presentFailure(
        DeviceProtectionDiagnostics.caught(error).report(
          I18N_KEYS.DeviceProtectionPasskeyCreateFailed,
        ),
      );
    } finally {
      state.deviceAuthorizationInProgress = false;
      state.isVerifying = false;
      state.isInitializing = false;
    }
    return DeviceProtectionActionOutcome.Incomplete;
  }

  private presentCeremonyFailure(
    failure: PasskeyCeremonyFailure | StorageOperationFailure,
  ): DeviceProtectionActionOutcome {
    this.state.errorMsg = this.state.t(failure.translationKey);
    switch (true) {
      case failure instanceof PasskeyCeremonyFailure:
        break;
      default:
        DeviceProtectionDiagnostics.warn(
          failure.report(failure.translationKey),
        );
        return DeviceProtectionActionOutcome.Incomplete;
    }
    const serializedContext = JSON.stringify(failure.diagnostic);
    switch (failure.disposition) {
      case "offerPin": {
        this.state.deviceProtectionStatus = DeviceProtectionStatus.PinSetup;
        const pinOffered: Parameters<typeof log.infoWithContext>[0] = {
          message: "passkeys unavailable; PIN offered",
          serializedContext,
        };
        log.infoWithContext(pinOffered);
        return DeviceProtectionActionOutcome.Incomplete;
      }
      case "notAllowed":
      case "unchanged": {
        const context: Parameters<typeof log.warnWithContext>[0] = {
          message: "passkey ceremony did not complete",
          serializedContext,
        };
        log.warnWithContext(context);
        switch (failure.disposition) {
          case "notAllowed":
            return DeviceProtectionActionOutcome.PasskeyNotAllowed;
          case "unchanged":
            return DeviceProtectionActionOutcome.Incomplete;
        }
      }
    }
  }

  async setupInvitedDeviceWithPasskey(): Promise<DeviceProtectionActionOutcome> {
    if (this.state.deviceProtectionStatus !== DeviceProtectionStatus.Missing)
      return DeviceProtectionActionOutcome.Incomplete;
    return this.authorizeExistingPasskey("protectInvited");
  }

  recoverDeviceProtectionWithPasskey(): Promise<DeviceProtectionActionOutcome> {
    return this.authorizeExistingPasskey("recover");
  }

  private async authorizeExistingPasskey(
    operation: ExistingPasskeyOperation,
  ): Promise<DeviceProtectionActionOutcome> {
    const state = this.state;
    if (!state.hasManager || state.isVerifying)
      return DeviceProtectionActionOutcome.Incomplete;
    state.isVerifying = true;
    state.errorMsg = "";
    let deviceIdentityUnlocked = false;
    try {
      const ceremony = await state.enqueueStorage(
        async (): Promise<
          Result<
            DeviceProtectionCeremonyOutcome,
            PasskeyCeremonyFailure | StorageOperationFailure
          >
        > => {
          const manager = state.admitManager();
          if (manager.isErr()) return storageErr(manager.error);
          const authorized = await new PasskeyDeviceProtection(manager.value)[
            operation
          ]();
          return authorized.map(
            () => DeviceProtectionCeremonyOutcome.Authorized,
          );
        },
      );
      if (ceremony.isErr()) {
        return this.presentCeremonyFailure(ceremony.error);
      }
      deviceIdentityUnlocked = true;
      const finishAuthorizedInitializationArgs2: Parameters<
        DeviceProtectionActions["finishAuthorizedInitialization"]
      >[0] = {
        mode: DeviceProtectionStatus.Passkey,
        initializeSession: true,
      };
      const initialized = await this.finishAuthorizedInitialization(
        finishAuthorizedInitializationArgs2,
      );
      if (initialized.isErr()) {
        const failedAuthorization: FailedDeviceAuthorization = {
          deviceIdentityUnlocked,
        };
        this.lockFailedAuthorization(failedAuthorization);
        this.presentFailure(
          initialized.error.report(initialized.error.translationKey),
        );
        return DeviceProtectionActionOutcome.Incomplete;
      }
      return DeviceProtectionActionOutcome.Ready;
    } catch (error) {
      const failedAuthorization: FailedDeviceAuthorization = {
        deviceIdentityUnlocked,
      };
      this.lockFailedAuthorization(failedAuthorization);
      this.presentFailure(
        DeviceProtectionDiagnostics.caught(error).report(
          I18N_KEYS.DeviceProtectionPasskeyUseFailed,
        ),
      );
    } finally {
      state.deviceAuthorizationInProgress = false;
      state.isVerifying = false;
      state.isInitializing = false;
    }
    return DeviceProtectionActionOutcome.Incomplete;
  }

  async setupPinDeviceProtection({
    pin,
    confirmPin,
    initializeSession,
  }: PinDeviceProtectionSetupRequest): Promise<DeviceProtectionActionOutcome> {
    const state = this.state;
    if (!state.hasManager || state.isVerifying)
      return DeviceProtectionActionOutcome.Incomplete;
    state.isVerifying = true;
    state.errorMsg = "";
    let deviceIdentityUnlocked = false;
    try {
      if (pin !== confirmPin) {
        state.errorMsg = state.t(I18N_KEYS.DeviceProtectionPinMismatch);
        return DeviceProtectionActionOutcome.Incomplete;
      }
      const authorization = await state.enqueueStorage(async () => {
        const admittedManager = state.admitManager();
        if (admittedManager.isErr()) return storageErr(admittedManager.error);
        try {
          await admittedManager.value.finish_pin_device_protection(pin);
          return storageOk(DeviceIdentityAuthorizationOutcome.Authorized);
        } catch (nativeFailure) {
          return storageErr(new NativeVaultStorageFailure(nativeFailure));
        }
      });
      if (authorization.isErr()) {
        this.presentFailure(
          authorization.error.report(I18N_KEYS.DeviceProtectionPinSetupFailed),
        );
        return DeviceProtectionActionOutcome.Incomplete;
      }
      deviceIdentityUnlocked = true;
      const finishAuthorizedInitializationArgs3: Parameters<
        DeviceProtectionActions["finishAuthorizedInitialization"]
      >[0] = { mode: DeviceProtectionStatus.Pin, initializeSession };
      const initialized = await this.finishAuthorizedInitialization(
        finishAuthorizedInitializationArgs3,
      );
      if (initialized.isErr()) {
        const failedAuthorization: FailedDeviceAuthorization = {
          deviceIdentityUnlocked,
        };
        this.lockFailedAuthorization(failedAuthorization);
        this.presentFailure(
          initialized.error.report(initialized.error.translationKey),
        );
        return DeviceProtectionActionOutcome.Incomplete;
      }
      return DeviceProtectionActionOutcome.Ready;
    } catch (error) {
      if (initializeSession) {
        const lockFailedAuthorizationArgs3: Parameters<
          DeviceProtectionActions["lockFailedAuthorization"]
        >[0] = { deviceIdentityUnlocked };
        this.lockFailedAuthorization(lockFailedAuthorizationArgs3);
      }
      this.presentFailure(
        DeviceProtectionDiagnostics.caught(error).report(
          I18N_KEYS.DeviceProtectionPinSetupFailed,
        ),
      );
    } finally {
      state.deviceAuthorizationInProgress = false;
      state.isVerifying = false;
      state.isInitializing = false;
    }
    return DeviceProtectionActionOutcome.Incomplete;
  }

  async unlockDeviceProtection({
    initializeSession,
  }: DeviceProtectionUnlockRequest): Promise<DeviceProtectionActionOutcome> {
    const state = this.state;
    if (!state.hasManager || state.isVerifying)
      return DeviceProtectionActionOutcome.Incomplete;
    state.isVerifying = true;
    state.errorMsg = "";
    let deviceIdentityUnlocked = false;
    try {
      const ceremony = await state.enqueueStorage(
        async (): Promise<
          Result<
            DeviceProtectionCeremonyOutcome,
            PasskeyCeremonyFailure | StorageOperationFailure
          >
        > => {
          const manager = state.admitManager();
          if (manager.isErr()) return storageErr(manager.error);
          const authorization = await new PasskeyDeviceProtection(
            manager.value,
          ).unlock();
          return authorization.map(
            () => DeviceProtectionCeremonyOutcome.Authorized,
          );
        },
      );
      if (ceremony.isErr()) {
        this.presentCeremonyFailure(ceremony.error);
        return DeviceProtectionActionOutcome.Incomplete;
      }
      deviceIdentityUnlocked = true;
      const finishAuthorizedInitializationArgs4: Parameters<
        DeviceProtectionActions["finishAuthorizedInitialization"]
      >[0] = {
        mode: DeviceProtectionStatus.Passkey,
        initializeSession,
      };
      const initialized = await this.finishAuthorizedInitialization(
        finishAuthorizedInitializationArgs4,
      );
      if (initialized.isErr()) {
        const failedAuthorization: FailedDeviceAuthorization = {
          deviceIdentityUnlocked,
        };
        this.lockFailedAuthorization(failedAuthorization);
        this.presentFailure(
          initialized.error.report(initialized.error.translationKey),
        );
        return DeviceProtectionActionOutcome.Incomplete;
      }
      return DeviceProtectionActionOutcome.Ready;
    } catch (error) {
      const failedAuthorization: FailedDeviceAuthorization = {
        deviceIdentityUnlocked,
      };
      this.lockFailedAuthorization(failedAuthorization);
      this.presentFailure(
        DeviceProtectionDiagnostics.caught(error).report(
          I18N_KEYS.DeviceProtectionPasskeyUnlockFailed,
        ),
      );
    } finally {
      state.deviceAuthorizationInProgress = false;
      state.isVerifying = false;
      state.isInitializing = false;
    }
    return DeviceProtectionActionOutcome.Incomplete;
  }

  async unlockPinDeviceProtection({
    pin,
    initializeSession,
  }: PinDeviceProtectionUnlockRequest): Promise<DeviceProtectionActionOutcome> {
    const state = this.state;
    if (!state.hasManager || state.isVerifying)
      return DeviceProtectionActionOutcome.Incomplete;
    state.isVerifying = true;
    state.errorMsg = "";
    let deviceIdentityUnlocked = false;
    try {
      const authorization = await state.enqueueStorage(async () => {
        const admittedManager = state.admitManager();
        if (admittedManager.isErr()) return storageErr(admittedManager.error);
        try {
          await admittedManager.value.unlock_pin_device_identity(pin);
          return storageOk(DeviceIdentityAuthorizationOutcome.Authorized);
        } catch (nativeFailure) {
          return storageErr(new NativeVaultStorageFailure(nativeFailure));
        }
      });
      if (authorization.isErr()) {
        this.presentFailure(
          authorization.error.report(I18N_KEYS.DeviceProtectionPinUnlockFailed),
        );
        return DeviceProtectionActionOutcome.Incomplete;
      }
      deviceIdentityUnlocked = true;
      const finishAuthorizedInitializationArgs5: Parameters<
        DeviceProtectionActions["finishAuthorizedInitialization"]
      >[0] = {
        mode: DeviceProtectionStatus.Pin,
        initializeSession,
      };
      const initialized = await this.finishAuthorizedInitialization(
        finishAuthorizedInitializationArgs5,
      );
      if (initialized.isErr()) {
        const failedAuthorization: FailedDeviceAuthorization = {
          deviceIdentityUnlocked,
        };
        this.lockFailedAuthorization(failedAuthorization);
        this.presentFailure(
          initialized.error.report(initialized.error.translationKey),
        );
        return DeviceProtectionActionOutcome.Incomplete;
      }
      return DeviceProtectionActionOutcome.Ready;
    } catch (error) {
      const lockFailedAuthorizationArgs5: Parameters<
        DeviceProtectionActions["lockFailedAuthorization"]
      >[0] = { deviceIdentityUnlocked };
      this.lockFailedAuthorization(lockFailedAuthorizationArgs5);
      this.presentFailure(
        DeviceProtectionDiagnostics.caught(error).report(
          I18N_KEYS.DeviceProtectionPinUnlockFailed,
        ),
      );
    } finally {
      state.deviceAuthorizationInProgress = false;
      state.isVerifying = false;
      state.isInitializing = false;
    }
    return DeviceProtectionActionOutcome.Incomplete;
  }
}

export class DeviceProtectionRecoveryActions {
  constructor(private readonly state: DeviceProtectionRecoveryState) {}

  private clearQuiescedRecoverySession(): void {
    const state = this.state;
    set_vault_session_locked(true);
    state.clearUnlockedSession(false);
    state.deviceId = "";
    state.devicePublicKey = "";
    state.providers = [];
    state.providersLoaded = false;
    state.useThisBrowser();
  }

  private applyPersistedProtectionStatus({
    status,
  }: PersistedProtectionStatusRequest): void {
    const state = this.state;
    state.deviceProtectionStatus = status;
    state.deviceProtectionLockedStatus =
      status === DeviceProtectionStatus.Pin
        ? DeviceProtectionStatus.Pin
        : DeviceProtectionStatus.Passkey;
  }

  private async refreshPersistedProtectionStatus(): Promise<
    Result<PersistedProtectionStatusRefreshOutcome, StorageOperationFailure>
  > {
    const state = this.state;
    try {
      const status = await state.enqueueExclusiveStorage(async () => {
        const admittedManager = state.admitManager();
        if (admittedManager.isErr()) return storageErr(admittedManager.error);
        try {
          return storageOk(
            await admittedManager.value.device_protection_status(),
          );
        } catch (nativeFailure) {
          return storageErr(new NativeVaultStorageFailure(nativeFailure));
        }
      });
      if (status.isErr()) {
        return storageErr(status.error);
      }
      const statusRequest: PersistedProtectionStatusRequest = {
        status: status.value,
      };
      this.applyPersistedProtectionStatus(statusRequest);
      return storageOk(PersistedProtectionStatusRefreshOutcome.Refreshed);
    } finally {
      state.adoptLocalDataStorageGeneration();
    }
  }

  async resetDeviceProtectionForRecovery({
    expectedAppId,
  }: DeviceProtectionRecoveryRequest): Promise<void> {
    const state = this.state;
    if (!state.hasManager || state.isVerifying) return;
    state.isVerifying = true;
    state.errorMsg = "";
    let localRecoveryAttempted = false;
    let peerTabsQuiesced = false;
    try {
      const quiescence =
        await browserDataLifecycle.quiesceOtherTabsForLocalRecovery();
      if (quiescence.isErr()) {
        state.errorMsg = state.t(quiescence.error.translationKey);
        return;
      }
      peerTabsQuiesced = true;
      const reset = await (async () => {
        try {
          return await state.enqueueExclusiveStorage(async () => {
            const admitted = state.admitManager();
            if (admitted.isErr()) return storageErr(admitted.error);
            const manager = admitted.value;
            let recoveryAppId = expectedAppId;
            if (!recoveryAppId) {
              try {
                recoveryAppId = await manager.local_identity_recovery_app_id();
              } catch (cause) {
                const lookup: Parameters<typeof log.warnWithContext>[0] = {
                  message: "device recovery identity lookup failed",
                  serializedContext: JSON.stringify(
                    OperationFailure.caught(cause).failure,
                  ),
                };
                log.warnWithContext(lookup);
                // Rust admits full recovery when the identity directory cannot be
                // read; an intact keyring still rejects an empty target.
              }
            }
            localRecoveryAttempted = true;
            try {
              await manager.reset_device_protection_for_recovery(recoveryAppId);
              return storageOk(await manager.device_protection_status());
            } catch (nativeFailure) {
              return storageErr(new NativeVaultStorageFailure(nativeFailure));
            }
          });
        } finally {
          state.adoptLocalDataStorageGeneration();
        }
      })();
      if (reset.isErr()) {
        const report = reset.error.report(
          I18N_KEYS.DeviceProtectionRecoveryFailed,
        );
        const key = DeviceProtectionDiagnostics.warn(report);
        if (localRecoveryAttempted) {
          this.clearQuiescedRecoverySession();
          const refreshed = await this.refreshPersistedProtectionStatus();
          if (refreshed.isErr()) {
            const refresh: Parameters<typeof log.warnWithContext>[0] = {
              message: "device protection refresh after recovery failed",
              serializedContext: JSON.stringify(refreshed.error.failure),
            };
            log.warnWithContext(refresh);
          }
        }
        state.errorMsg = state.t(key);
        return;
      }
      const persistedStatus: PersistedProtectionStatusRequest = {
        status: reset.value,
      };
      this.applyPersistedProtectionStatus(persistedStatus);
      this.clearQuiescedRecoverySession();
      const recoveryCompleteKey =
        reset.value === DeviceProtectionStatus.Missing
          ? I18N_KEYS.DeviceProtectionRecoveryComplete
          : I18N_KEYS.DeviceProtectionRecoverySurvivorComplete;
      state.showSuccess(state.t(recoveryCompleteKey));
    } finally {
      if (peerTabsQuiesced) {
        const reloaded =
          await browserDataLifecycle.reloadQuiescedTabsAfterLocalRecovery();
        if (reloaded.isErr()) {
          state.dismissSuccess();
          state.errorMsg = state.t(reloaded.error.translationKey);
          log.warn("could not reload tabs after device protection recovery");
        }
      }
      state.isVerifying = false;
    }
  }
}
