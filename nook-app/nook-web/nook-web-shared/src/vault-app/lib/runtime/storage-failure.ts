import {
  classify_vault_recovery_error,
  failure_report,
  read_nook_failure,
  type FailureReport,
  type FailureReportRequest,
  type MessageKey,
  type NookFailure,
  type ProviderDraftGap,
  type VaultRecoveryErrorKind,
} from "$app-wasm";
import { I18N_KEYS } from "../../../generated/i18n-keys";

export enum VaultStorageFailureKind {
  DeletionActive = "deletionActive",
  GenerationChanged = "generationChanged",
  GenerationUnavailable = "generationUnavailable",
  LockUnavailable = "lockUnavailable",
  LockFailed = "lockFailed",
  DeviceAuthorizationRequired = "deviceAuthorizationRequired",
  LocalFolderUnavailable = "localFolderUnavailable",
  ManagerUnavailable = "managerUnavailable",
  TimedOut = "timedOut",
  OperationFailed = "operationFailed",
  VerificationInProgress = "verificationInProgress",
  SentinelActionUnavailable = "sentinelActionUnavailable",
  /** The provider draft lacks what it needs to connect; Rust names the gap. */
  ProviderDraftIncomplete = "providerDraftIncomplete",
  VaultSelectionFailed = "vaultSelectionFailed",
  DuplicateProvider = "duplicateProvider",
  LocalFolderUnsupported = "localFolderUnsupported",
  LocalFolderAutomationUnavailable = "localFolderAutomationUnavailable",
  PeerTimeout = "peerTimeout",
  PeerFailed = "peerFailed",
  BroadcastFailed = "broadcastFailed",
  BrowserCleanupFailed = "browserCleanupFailed",
  DatabaseCleanupFailed = "databaseCleanupFailed",
  LoggingCleanupFailed = "loggingCleanupFailed",
  ReloadFailed = "reloadFailed",
  ExtensionPublicationFailed = "extensionPublicationFailed",
  ExtensionApprovalContextChanged = "extensionApprovalContextChanged",
  ExtensionProvidersHandOverFailed = "extensionProvidersHandOverFailed",
}

/** Rust owns the cause and the choice of translated message. A caught
 * exception never enters UI state, logs or a second classification pass. */
export class OperationFailure {
  constructor(readonly failure: NookFailure) {}

  static caught<Thrown>(cause: Thrown): OperationFailure {
    switch (true) {
      case cause instanceof Error:
        return new OperationFailure(read_nook_failure(cause));
      default: {
        const failure: NookFailure = { kind: "foreign", detail: { class: "nonError" } };
        return new OperationFailure(failure);
      }
    }
  }

  report(operation: MessageKey): FailureReport {
    const request: FailureReportRequest = { failure: this.failure, operation };
    return failure_report(request);
  }
}

type AppStorageFailureKind = Exclude<
  VaultStorageFailureKind,
  VaultStorageFailureKind.ProviderDraftIncomplete | VaultStorageFailureKind.OperationFailed
>;

interface VaultStorageFailureRequest {
  readonly kind: VaultStorageFailureKind;
  readonly failure: NookFailure;
}

type VaultStorageFailureInput = AppStorageFailureKind | VaultStorageFailureRequest;

/** Keep the browser's queue/invalidation kind alongside the typed source. */
export class VaultStorageFailure extends OperationFailure {
  readonly kind: VaultStorageFailureKind;

  constructor(input: VaultStorageFailureInput) {
    switch (true) {
      case typeof input === "string":
        super(VaultStorageFailure.browser(input));
        this.kind = input;
        break;
      default:
        super(input.failure);
        this.kind = input.kind;
        break;
    }
  }

  get recoveryKind(): VaultRecoveryErrorKind {
    return classify_vault_recovery_error(this.failure);
  }

  get translationKey(): MessageKey {
    return this.report(I18N_KEYS.AuthStorageSyncFailed).messageKey;
  }

  private static browser(kind: AppStorageFailureKind): NookFailure {
    switch (true) {
      case kind === VaultStorageFailureKind.DeviceAuthorizationRequired:
        return { kind: "refusal", detail: { kind: "deviceProtectionAuthorizationRequired" } };
      default:
        return { kind: "browser", detail: kind };
    }
  }
}

export function isLocalDataInvalidationFailure(
  failure: VaultStorageFailure,
): boolean {
  return (
    failure.kind === VaultStorageFailureKind.GenerationChanged ||
    failure.kind === VaultStorageFailureKind.GenerationUnavailable ||
    failure.kind === VaultStorageFailureKind.DeletionActive
  );
}

export class NativeVaultStorageFailure<NativeCause = Error | string> extends VaultStorageFailure {
  constructor(cause: NativeCause) {
    const request: VaultStorageFailureRequest = {
      kind: VaultStorageFailureKind.OperationFailed,
      failure: OperationFailure.caught(cause).failure,
    };
    super(request);
  }
}

export class ProviderDraftIncompleteFailure extends VaultStorageFailure {
  constructor(readonly gap: ProviderDraftGap) {
    const request: VaultStorageFailureRequest = {
      kind: VaultStorageFailureKind.ProviderDraftIncomplete,
      failure: { kind: "draft", detail: gap },
    };
    super(request);
  }
}
