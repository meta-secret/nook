import type {
  NookDevicePassphraseSetup,
  NookPendingFirstDevice,
} from "$app-wasm";
import type { FailureReport, MessageKey, NookVaultManager } from "$app-wasm";
import type { OAuthFailure } from "$lib/auth/oauth-failure";
import {
  NativeVaultStorageFailure,
  OperationFailure,
  VaultStorageFailure,
  VaultStorageFailureKind,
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
import type { VaultState } from "$lib/vault.svelte";
import { ActiveVaultKind } from "$lib/vault/state/provider.svelte";
import {
  DeviceProtectionStatus,
  providers_visible_while_device_locked,
  set_vault_session_locked,
} from "$app-wasm";

const log = browserLogRuntime.createLogger("vault-device-protection");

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
}

interface VaultDeviceProtectionSetupRequest {
  /** Welcome can present an explicit retry instead of a global error. */
  readonly welcomeRegistration?: true;
  readonly initializeSession: boolean;
}

export enum DevicePassphraseOperation {
  Enroll = "enroll",
  Unlock = "unlock",
}

export type DevicePassphraseRequest = {
  readonly initializeSession: boolean;
  readonly pin: string;
} & (
  | {
      readonly operation: DevicePassphraseOperation.Enroll;
      readonly setup: NookDevicePassphraseSetup;
    }
  | { readonly operation: DevicePassphraseOperation.Unlock }
);

enum DevicePassphraseSubmissionKind {
  Pending,
  Unlock,
  Consumed,
}

type DevicePassphraseSubmissionState =
  | {
      readonly kind: DevicePassphraseSubmissionKind.Pending;
      readonly setup: NookDevicePassphraseSetup;
      readonly pin: string;
    }
  | {
      readonly kind: DevicePassphraseSubmissionKind.Unlock;
      readonly pin: string;
    }
  | { readonly kind: DevicePassphraseSubmissionKind.Consumed };

/** Transfer the handle to WASM once or release it if storage admission fails. */
class DevicePassphraseSubmission {
  private state: DevicePassphraseSubmissionState;

  constructor(request: DevicePassphraseRequest) {
    this.state = DevicePassphraseSubmission.start(request);
  }

  private static start(
    request: DevicePassphraseRequest,
  ): DevicePassphraseSubmissionState {
    switch (request.operation) {
      case DevicePassphraseOperation.Enroll:
        return {
          kind: DevicePassphraseSubmissionKind.Pending,
          setup: request.setup,
          pin: request.pin,
        };
      case DevicePassphraseOperation.Unlock:
        return {
          kind: DevicePassphraseSubmissionKind.Unlock,
          pin: request.pin,
        };
    }
  }

  release(): void {
    const previous = this.state;
    this.state = { kind: DevicePassphraseSubmissionKind.Consumed };
    switch (previous.kind) {
      case DevicePassphraseSubmissionKind.Pending:
        previous.setup.free();
        return;
      case DevicePassphraseSubmissionKind.Unlock:
      case DevicePassphraseSubmissionKind.Consumed:
        return;
    }
  }

  async authorize(
    manager: NookVaultManager,
  ): Promise<DeviceProtectionActionOutcome> {
    const previous = this.state;
    this.state = { kind: DevicePassphraseSubmissionKind.Consumed };
    switch (previous.kind) {
      case DevicePassphraseSubmissionKind.Pending:
        // wasm-bindgen consumes the setup even if confirmation fails.
        await manager.setup_device_protection_with_device_passphrase(
          previous.setup,
          previous.pin,
        );
        return DeviceProtectionActionOutcome.Ready;
      case DevicePassphraseSubmissionKind.Unlock:
        await manager.unlock_device_protection_with_device_passphrase(
          previous.pin,
        );
        return DeviceProtectionActionOutcome.Ready;
      case DevicePassphraseSubmissionKind.Consumed:
        return DeviceProtectionActionOutcome.Incomplete;
    }
  }
}

function devicePassphraseFailure(operation: DevicePassphraseOperation) {
  switch (operation) {
    case DevicePassphraseOperation.Enroll:
      return I18N_KEYS.DeviceProtectionDevicePassphraseSetupFailed;
    case DevicePassphraseOperation.Unlock:
      return I18N_KEYS.DeviceProtectionDevicePassphraseUnlockFailed;
  }
}

interface DeviceProtectionUnlockRequest {
  readonly initializeSession: boolean;
}

interface FirstDevicePreparation {
  readonly onPrepared: (pending: NookPendingFirstDevice) => void;
  readonly isCurrent: () => boolean;
}

interface FirstDeviceCommit {
  readonly pending: NookPendingFirstDevice;
  readonly isCurrent: () => boolean;
}

interface InitializationRequest extends DeviceProtectionUnlockRequest {
  readonly isCurrent?: () => boolean;
  readonly method?:
    DeviceProtectionStatus.DevicePassphrase | DeviceProtectionStatus.Passkey;
}

type DeviceProtectionRecoveryManager = Pick<
  NookVaultManager,
  | "local_keyring_recovery_app_id"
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
  RegistrationIncomplete = "registration-incomplete",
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
          // An engine call still in flight holds the keyring; lock it as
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
    initializeSession,
    method = DeviceProtectionStatus.Passkey,
    isCurrent,
  }: InitializationRequest): Promise<
    Result<
      AuthorizedDeviceInitializationOutcome,
      StorageOperationFailure | OAuthFailure
    >
  > {
    const state = this.state;
    state.deviceAuthorizationInProgress = true;
    state.deviceProtectionLockedStatus = method;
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
    if (isCurrent && !isCurrent())
      return storageErr(
        new VaultStorageFailure(
          VaultStorageFailureKind.DeviceAuthorizationRequired,
        ),
      );
    state.deviceProtectionStatus = DeviceProtectionStatus.Unlocked;
    // The keyring is open again, so an idle expiry no longer applies.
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
    welcomeRegistration,
    initializeSession,
  }: VaultDeviceProtectionSetupRequest): Promise<DeviceProtectionActionOutcome> {
    const state = this.state;
    if (!state.hasManager || state.isVerifying)
      return DeviceProtectionActionOutcome.Incomplete;
    state.isVerifying = true;
    state.errorMsg = "";
    let deviceIdentityUnlocked = false;
    try {
      const protectionRequest: DeviceProtectionSetup = {
        passkeyLabel: state.t(I18N_KEYS.DeviceProtectionPasskeyDefaultLabel),
      };
      const ceremony = await state.enqueueStorage(
        async (): Promise<
          Result<
            DeviceProtectionCeremonyOutcome,
            PasskeyCeremonyFailure | StorageOperationFailure
          >
        > => {
          const manager = state.admitManager();
          if (manager.isErr()) return storageErr(manager.error);
          const protection = await new PasskeyDeviceProtection(
            manager.value,
          ).setup(protectionRequest);
          return protection.map(
            () => DeviceProtectionCeremonyOutcome.Authorized,
          );
        },
      );
      if (ceremony.isErr()) {
        const failure = ceremony.error;
        if (
          welcomeRegistration &&
          failure.sourceType === "passkey" &&
          failure.diagnostic.action === "create" &&
          failure.disposition === "notAllowed"
        ) {
          return DeviceProtectionActionOutcome.RegistrationIncomplete;
        }
        this.presentCeremonyFailure(failure);
        return DeviceProtectionActionOutcome.Incomplete;
      }
      deviceIdentityUnlocked = true;
      const finishAuthorizedInitializationArgs: Parameters<
        DeviceProtectionActions["finishAuthorizedInitialization"]
      >[0] = { initializeSession };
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
        OperationFailure.caught(error).report(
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
    switch (failure.sourceType) {
      case "passkey":
        break;
      case "storage":
        DeviceProtectionDiagnostics.warn(
          failure.report(failure.translationKey),
        );
        return DeviceProtectionActionOutcome.Incomplete;
    }
    const context: Parameters<typeof log.warnWithContext>[0] = {
      message: "passkey ceremony did not complete",
      serializedContext: JSON.stringify(failure.diagnostic),
    };
    log.warnWithContext(context);
    switch (failure.disposition) {
      case "notAllowed":
        return DeviceProtectionActionOutcome.PasskeyNotAllowed;
      case "unchanged":
        return DeviceProtectionActionOutcome.Incomplete;
    }
  }

  setupInvitedDeviceWithPasskey(): Promise<DeviceProtectionActionOutcome> {
    return this.setupLocalDeviceWithPasskey();
  }

  /** New vaults and invitations both need an independent local device key.
   * Only an explicit recovery should derive a prior member's identity. */
  async setupLocalDeviceWithPasskey(): Promise<DeviceProtectionActionOutcome> {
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
        OperationFailure.caught(error).report(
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

  /** A successful assertion alone grants no session and writes no device. */
  async prepareFirstDevice({
    onPrepared,
    isCurrent,
  }: FirstDevicePreparation): Promise<DeviceProtectionActionOutcome> {
    const state = this.state;
    const epoch = state.sessionEpoch;
    const current = () =>
      state.sessionEpoch === epoch &&
      state.deviceProtectionStatus === DeviceProtectionStatus.Missing &&
      isCurrent();
    if (!state.hasManager || state.isVerifying || !current())
      return DeviceProtectionActionOutcome.Incomplete;
    state.isVerifying = true;
    state.errorMsg = "";
    try {
      const ceremony = await state.enqueueStorage<
        NookPendingFirstDevice | DeviceProtectionActionOutcome.Incomplete,
        PasskeyCeremonyFailure | StorageOperationFailure
      >(async () => {
        if (!current())
          return storageOk(DeviceProtectionActionOutcome.Incomplete);
        const manager = state.admitManager();
        if (manager.isErr()) return storageErr(manager.error);
        return new PasskeyDeviceProtection(manager.value).prepareFirstDevice();
      });
      if (ceremony.isErr())
        return current()
          ? this.presentCeremonyFailure(ceremony.error)
          : DeviceProtectionActionOutcome.Incomplete;
      if (ceremony.value === DeviceProtectionActionOutcome.Incomplete)
        return ceremony.value;
      if (!current()) {
        ceremony.value.free();
        return DeviceProtectionActionOutcome.Incomplete;
      }
      onPrepared(ceremony.value);
      return DeviceProtectionActionOutcome.Ready;
    } catch {
      if (current())
        state.errorMsg = state.t(I18N_KEYS.DeviceProtectionPasskeyUseFailed);
      return DeviceProtectionActionOutcome.Incomplete;
    } finally {
      state.isVerifying = false;
    }
  }

  /** Takes ownership before storage admission. WASM consumes the handle even on rejection. */
  async commitFirstDevice({
    pending,
    isCurrent,
  }: FirstDeviceCommit): Promise<DeviceProtectionActionOutcome> {
    const state = this.state;
    const epoch = state.sessionEpoch;
    const current = () =>
      state.sessionEpoch === epoch &&
      state.deviceProtectionStatus === DeviceProtectionStatus.Missing &&
      isCurrent();
    if (!state.hasManager || state.isVerifying || !current()) {
      pending.free();
      return DeviceProtectionActionOutcome.Incomplete;
    }
    state.isVerifying = true;
    state.errorMsg = "";
    let transferred = false;
    let deviceIdentityUnlocked = false;
    try {
      const committed =
        await state.enqueueStorage<DeviceProtectionActionOutcome>(async () => {
          if (!current())
            return storageOk(DeviceProtectionActionOutcome.Incomplete);
          const manager = state.admitManager();
          if (manager.isErr()) return storageErr(manager.error);
          transferred = true;
          try {
            await manager.value.commit_first_device(pending);
          } catch (failure) {
            return storageErr(new NativeVaultStorageFailure(failure));
          }
          deviceIdentityUnlocked = true;
          return storageOk(DeviceProtectionActionOutcome.Ready);
        });
      if (committed.isErr()) {
        if (current()) this.presentCeremonyFailure(committed.error);
        return DeviceProtectionActionOutcome.Incomplete;
      }
      if (committed.value !== DeviceProtectionActionOutcome.Ready || !current())
        return DeviceProtectionActionOutcome.Incomplete;
      const initialization: InitializationRequest = {
        initializeSession: true,
        isCurrent: current,
      };
      const initialized =
        await this.finishAuthorizedInitialization(initialization);
      if (initialized.isErr()) {
        if (!current()) return DeviceProtectionActionOutcome.Incomplete;
        this.presentFailure(
          initialized.error.report(initialized.error.translationKey),
        );
        return DeviceProtectionActionOutcome.Incomplete;
      }
      if (state.sessionEpoch !== epoch)
        return DeviceProtectionActionOutcome.Incomplete;
      deviceIdentityUnlocked = false;
      return DeviceProtectionActionOutcome.Ready;
    } catch {
      if (current())
        state.errorMsg = state.t(I18N_KEYS.DeviceProtectionPasskeyUseFailed);
      return DeviceProtectionActionOutcome.Incomplete;
    } finally {
      if (!transferred) pending.free();
      if (deviceIdentityUnlocked && !state.isAuthenticated) {
        const failed: FailedDeviceAuthorization = { deviceIdentityUnlocked };
        this.lockFailedAuthorization(failed);
      }
      state.deviceAuthorizationInProgress = false;
      state.isVerifying = false;
    }
  }

  async beginDevicePassphrase(): Promise<
    Result<NookDevicePassphraseSetup, StorageOperationFailure>
  > {
    const state = this.state;
    return state.enqueueStorage<NookDevicePassphraseSetup>(async () => {
      const manager = state.admitManager();
      if (manager.isErr()) return storageErr(manager.error);
      try {
        return storageOk(await manager.value.begin_device_passphrase_setup());
      } catch (failure) {
        return storageErr(new NativeVaultStorageFailure(failure));
      }
    });
  }

  async authorizeDevicePassphrase(
    request: DevicePassphraseRequest,
  ): Promise<DeviceProtectionActionOutcome> {
    const state = this.state;
    const submission = new DevicePassphraseSubmission(request);
    if (!state.hasManager || state.isVerifying) {
      submission.release();
      return DeviceProtectionActionOutcome.Incomplete;
    }
    state.isVerifying = true;
    state.errorMsg = "";
    const epoch = state.sessionEpoch;
    let deviceIdentityUnlocked = false;
    try {
      // Yield before the synchronous KDF so the cleared field and busy
      // indication can render. This is a single user-triggered operation.
      await new Promise<void>((resolve) => setTimeout(resolve, 0));
      const ceremony =
        await state.enqueueStorage<DeviceProtectionActionOutcome>(async () => {
          const manager = state.admitManager();
          if (manager.isErr()) return storageErr(manager.error);
          if (state.sessionEpoch !== epoch)
            return storageOk(DeviceProtectionActionOutcome.Incomplete);
          try {
            const outcome = await submission.authorize(manager.value);
            deviceIdentityUnlocked =
              outcome === DeviceProtectionActionOutcome.Ready;
            return storageOk(outcome);
          } catch {
            return storageOk(DeviceProtectionActionOutcome.Incomplete);
          }
        });
      if (
        ceremony.isOk() &&
        ceremony.value === DeviceProtectionActionOutcome.Ready &&
        state.sessionEpoch === epoch
      ) {
        const initialization: InitializationRequest = {
          initializeSession: request.initializeSession,
          method: DeviceProtectionStatus.DevicePassphrase,
        };
        const initialized =
          await this.finishAuthorizedInitialization(initialization);
        if (initialized.isOk() && state.sessionEpoch === epoch)
          return DeviceProtectionActionOutcome.Ready;
      }
    } catch {
      // Never propagate or serialize native failures from secret entry.
    } finally {
      submission.release();
      state.deviceAuthorizationInProgress = false;
      state.isVerifying = false;
      state.isInitializing = false;
    }
    if (deviceIdentityUnlocked) {
      const locked = await state.lockDeviceProtection();
      if (locked.isErr()) {
        state.errorMsg = state.t(locked.error.translationKey);
        return DeviceProtectionActionOutcome.Incomplete;
      }
    }
    state.errorMsg = state.t(devicePassphraseFailure(request.operation));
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
        OperationFailure.caught(error).report(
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
      status === DeviceProtectionStatus.DevicePassphrase
        ? status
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
                recoveryAppId = await manager.local_keyring_recovery_app_id();
              } catch (cause) {
                const lookup: Parameters<typeof log.warnWithContext>[0] = {
                  message: "device recovery keyring lookup failed",
                  serializedContext: JSON.stringify(
                    OperationFailure.caught(cause).failure,
                  ),
                };
                log.warnWithContext(lookup);
                // Rust admits full recovery when the keyring directory cannot be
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
