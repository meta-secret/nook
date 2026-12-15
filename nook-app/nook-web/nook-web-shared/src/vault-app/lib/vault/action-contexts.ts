import type {
  ActiveVaultSyncSchedule,
  SyncScheduleRequest,
  VaultSyncTrigger,
} from "$lib/vault/sync-schedule";
export type { SyncScheduleRequest } from "$lib/vault/sync-schedule";
import type { ProviderRosterRound } from "$lib/vault/provider-roster-round.svelte";
import type { FirstCloudConnection } from "$lib/vault/provider-connection-progress";
import type { ProviderSnapshotUpdate } from "$lib/vault/provider-row-update";
import type {
  ProviderSyncMetadataUpdateOutcome,
  VaultSynchronizationResult,
} from "$lib/vault/sync.svelte";
import type { ActiveVaultAuthSyncOutcome } from "$lib/vault/local-login";
import type { ProviderSyncOutcome } from "$lib/vault/provider-sync.svelte";
import type { Result } from "neverthrow";
import type { VaultStorageFailure } from "$lib/runtime/storage-failure";
import type { OAuthFailure } from "$lib/auth/oauth-failure";
import type { NookStorageConnection } from "$app-wasm";
export type { NookStorageConnection } from "$app-wasm";
import type {
  NookProviderSyncRevision,
  NookRuntimeConfig,
  ProviderSyncFailureHandling,
  ProviderSyncFreshness,
  ProviderSyncVisibility,
  ProviderCredentialReadiness,
} from "$app-wasm";
import type { NookVaultSyncResult, VaultAccessStatus } from "$lib/nook";
import type { ProviderKind, StorageProvider } from "$lib/auth/providers";
import type {
  ProviderRemovalOutcome,
  ProviderPersistenceOutcome,
  ProviderSaveOutcome,
} from "$lib/vault/providers.svelte";
import type {
  LocalVaultCatalog,
  LocalProviderLookup,
  StagedRemoteStorage,
  VaultProviderState,
} from "$lib/vault/state/provider.svelte";
import type { VaultRuntimeState } from "$lib/vault/state/runtime.svelte";
import type { VaultSecretsState } from "$lib/vault/state/secrets.svelte";
import type { VaultSentinelState } from "$lib/vault/state/sentinel.svelte";
import type { VaultSessionState } from "$lib/vault/state/session.svelte";
import type { VaultSyncState } from "$lib/vault/state/sync.svelte";
import type { VaultUiState } from "$lib/vault/state/ui.svelte";
import type { VaultArchitecture } from "$lib/vault/architecture-model";
import type { TranslationRequest } from "$lib/vault/translation";
import type { WorkspaceSection } from "$lib/vault/state/ui.svelte";
import type { EventOutboxRequest } from "$lib/vault/sync-operation-state";
import type { VaultOperationStale } from "$lib/runtime/vault-operation-stale";
export type SecretPageRefreshSnapshot = {
  readonly displayedSecretCount: number;
  readonly totalSecretCount: number;
  readonly pageOffset: number;
  readonly query: string;
};

export type ProjectionConflictRefreshSnapshot = {
  readonly replacementConflictCount: number;
  readonly securityConflictCount: number;
};

export type DeviceIdentityInitializationSnapshot = {
  readonly deviceId: string;
  readonly devicePublicKey: string;
};

export enum OAuthTokenFreshnessKind {
  NotConfigured = "not-configured",
  AlreadyFresh = "already-fresh",
  Refreshed = "refreshed",
}

export type OAuthTokenFreshnessOutcome =
  | { readonly kind: OAuthTokenFreshnessKind.NotConfigured }
  | { readonly kind: OAuthTokenFreshnessKind.AlreadyFresh }
  | { readonly kind: OAuthTokenFreshnessKind.Refreshed };

export enum RosterHydrationKind {
  Skipped = "skipped",
  Hydrated = "hydrated",
}

export type RosterHydrationOutcome =
  | { readonly kind: RosterHydrationKind.Skipped }
  | {
      readonly kind: RosterHydrationKind.Hydrated;
      readonly pendingJoinCount: number;
      readonly vaultMemberCount: number;
    };

export enum EventOutboxFlushKind {
  Unavailable = "unavailable",
  LocalFolderSynchronized = "local-folder-synchronized",
  RemoteOutboxFlushed = "remote-outbox-flushed",
}

export type EventOutboxFlushOutcome =
  | { readonly kind: EventOutboxFlushKind.Unavailable }
  | {
      readonly kind: EventOutboxFlushKind.LocalFolderSynchronized;
      readonly outcome: ProviderSyncOutcome;
    }
  | {
      readonly kind: EventOutboxFlushKind.RemoteOutboxFlushed;
      readonly requestKind: EventOutboxRequest["kind"];
    };

export type LocalSaveFanOutOutcome = {
  readonly publishedEventRecordCount: number;
  readonly outboxFlushes: readonly EventOutboxFlushOutcome[];
};

export enum VaultSyncApplicationKind {
  AuthenticatedRosterApplied = "authenticated-roster-applied",
  AutoConnectScheduled = "auto-connect-scheduled",
  AutoConnectNotRequired = "auto-connect-not-required",
  JoinApprovalMarkedPending = "join-approval-marked-pending",
  UnauthenticatedUpdateIgnored = "unauthenticated-update-ignored",
}

export type VaultSyncApplicationOutcome = {
  readonly kind: VaultSyncApplicationKind;
};

export type ExtensionEventLogPublicationSnapshot = {
  readonly vaultStoreId: string;
  readonly publishedRecordCount: number;
};

export type VaultArchitectureRefreshSnapshot = {
  readonly deviceMode: VaultArchitecture["device_mode"];
  readonly vaultType: VaultArchitecture["vault_type"];
  readonly replicationType: VaultArchitecture["replication_type"];
};

type ProviderStateFields = Pick<
  VaultProviderState,
  | "activeVault"
  | "addProviderOpen"
  | "clearLoginSetup"
  | "activateLoginSetup"
  | "hasActiveVaultStore"
  | "icloudOAuthBusy"
  | "icloudOAuthPreparing"
  | "icloudOAuthReady"
  | "localFolderBackupSupported"
  | "localVaultCatalog"
  | "localVaults"
  | "localVaultPresent"
  | "keyringRecoveryActive"
  | "loginSetup"
  | "providerDraft"
  | "stageProviderDraft"
  | "useThisBrowser"
  | "forgetDraftCredentials"
  | "localVaultPresence"
  | "openActiveVault"
  | "providers"
  | "remoteVaultChoices"
  | "providersLoaded"
  | "hasSelectedLoginVaultStore"
  | "selectedLoginVault"
  | "selectLoginVault"
>;

type ProviderRuntimeFields = Pick<
  VaultRuntimeState,
  "clientPolicy" | "errorMsg" | "isVerifying" | "providerConnectionPhase"
>;

type ProviderSessionFields = Pick<
  VaultSessionState,
  "isAuthenticated" | "joinEnrollmentPrompt" | "hasManager" | "admitManager"
>;

interface SharedStorageActionsContext {
  enqueueStorage<T, E = VaultStorageFailure>(
    operation: () => Result<T, E> | Promise<Result<T, E>>,
  ): Promise<Result<T, E | VaultStorageFailure>>;
  t(request: TranslationRequest): string;
}

type ProviderPersistenceOptions = {
  readonly current?: () => boolean;
  readonly replace: boolean;
  readonly providers: readonly StorageProvider[];
};

export enum InitialProviderConnection {
  Published = "published",
  Import = "import",
}

export type ProviderSyncRequest = {
  readonly trigger?: VaultSyncTrigger;
  readonly rosterRound?: ProviderRosterRound;
  /** A pull alone cannot certify that a new mount published its first events. */
  readonly initialConnection?: InitialProviderConnection;
  readonly providerId: string;
  readonly visibility: ProviderSyncVisibility;
  readonly failureHandling: ProviderSyncFailureHandling;
};

interface ProviderActionPorts extends SharedStorageActionsContext {
  readonly activeVaultProviders: StorageProvider[];
  readonly localProvider: LocalProviderLookup;
  readonly syncProviders: StorageProvider[];
  applyActiveProviderCredentials(): void;
  assessVaultConnectStatus(
    args: NookStorageConnection,
  ): Promise<Result<VaultAccessStatus, VaultStorageFailure>>;
  clearUnlockedSession(resetManager?: boolean): void;
  connectAndSyncStagedProvider(): Promise<void>;
  dismissSuccess(): void;
  ensureProviderSaved(
    attempt?: FirstCloudConnection,
  ): Promise<Result<ProviderSaveOutcome, VaultStorageFailure>>;
  flushRemoteEventOutboxNow(
    request: EventOutboxRequest,
  ): Promise<Result<EventOutboxFlushOutcome, VaultStorageFailure>>;
  loadDb(): Promise<void>;
  persistProviders(
    options: ProviderPersistenceOptions,
  ): Promise<Result<ProviderPersistenceOutcome, VaultStorageFailure>>;
  resetVaultSessionState(resetManager?: boolean): void;
  showSuccess(message: string): void;
  stagedRemoteStorageArgs(): StagedRemoteStorage;
  syncProviderById(
    request: ProviderSyncRequest,
  ): Promise<Result<ProviderSyncOutcome, VaultStorageFailure | OAuthFailure>>;
  wasmStorageArgs(): Result<NookStorageConnection, VaultStorageFailure>;
}

export type ProviderActionsContext = ProviderStateFields &
  ProviderRuntimeFields &
  ProviderSessionFields &
  ProviderActionPorts;

export type ActiveProviderCredentialsContext = Pick<
  ProviderActionsContext,
  | "loginSetup"
  | "providerDraft"
  | "stageProviderDraft"
  | "localVaultPresence"
  | "syncProviders"
>;

export type ProviderSaveContext = Pick<
  ProviderActionsContext,
  | "activeVault"
  | "addProviderOpen"
  | "applyActiveProviderCredentials"
  | "clearLoginSetup"
  | "enqueueStorage"
  | "errorMsg"
  | "hasActiveVaultStore"
  | "hasManager"
  | "isAuthenticated"
  | "keyringRecoveryActive"
  | "loginSetup"
  | "providerDraft"
  | "stageProviderDraft"
  | "persistProviders"
  | "providers"
  | "admitManager"
  | "selectedLoginVault"
  | "t"
>;

type SyncProviderFields = Pick<
  VaultProviderState,
  | "activeVault"
  | "addProviderOpen"
  | "clearKeyringProviderSession"
  | "clearLoginSetup"
  | "activateLoginSetup"
  | "clearSelectedLoginVaultStore"
  | "localVaultPresent"
  | "localVaults"
  | "loginSetup"
  | "providers"
  | "openActiveVault"
  | "selectLoginVault"
>;

type SyncRuntimeFields = Pick<
  VaultRuntimeState,
  | "clientPolicy"
  | "clearScheduledSyncInvalidationAlert"
  | "errorMsg"
  | "errorMsgRevision"
  | "isSaving"
  | "isVerifying"
  | "recordScheduledSyncInvalidationAlert"
>;

type SyncSessionFields = Pick<
  VaultSessionState,
  | "awaitingJoinApproval"
  | "deviceId"
  | "deviceProtectionLockedStatus"
  | "deviceProtectionStatus"
  | "devicePublicKey"
  | "isAuthenticated"
  | "sessionEpoch"
  | "isInviteBusy"
  | "joinEnrollmentPrompt"
  | "hasManager"
  | "admitManager"
  | "pendingJoins"
  | "sessionExpiredByIdle"
  | "vaultMembers"
>;

type SyncStateFields = Pick<
  VaultSyncState,
  | "beginManualProviderSync"
  | "clearSyncingProvider"
  | "isFanOutSyncing"
  | "isSyncing"
  | "manualProviderSync"
  | "markSynced"
  | "clearProjectionConflicts"
  | "replacementConflicts"
  | "replaceProjectionConflicts"
  | "securityConflicts"
> & {
  fanOutSyncChain: Promise<void>;
  readonly activeSyncSchedule: ActiveVaultSyncSchedule | false;
  isSyncScheduled(): boolean;
  scheduleSync(request: SyncScheduleRequest): void;
};

type StorageTimeoutRace<T, E> = {
  readonly promise: Promise<Result<T, E>>;
  readonly releaseLateValue: (value: T) => void;
};

export type SyncFromProvidersRequest = {
  readonly trigger?: VaultSyncTrigger;
  readonly visibility: ProviderSyncVisibility;
  readonly freshness: ProviderSyncFreshness;
};

export type ProviderSyncMetadataRequest = {
  readonly rosterRound?: ProviderRosterRound;
  readonly providerId: string;
  readonly yaml: string;
  readonly revision: NookProviderSyncRevision;
};

interface SyncActionPorts extends SharedStorageActionsContext {
  readonly deviceProtectionReady: boolean;
  readonly localDataDeletionStarted: boolean;
  readonly runtimeConfig: NookRuntimeConfig;
  readonly syncProviders: StorageProvider[];
  applyVaultSyncResult(
    result: NookVaultSyncResult,
  ): Result<VaultSyncApplicationOutcome, VaultStorageFailure>;
  clearSyncingProvider(): void;
  stopScheduledSync(): boolean;
  clearUnlockedSession(resetManager?: boolean): void;
  beginAddProvider(): void;
  beginProviderSetup(kind: ProviderKind): void;
  openSection(section: WorkspaceSection): void;
  ensureOAuthTokensFresh(): Promise<
    Result<
      OAuthTokenFreshnessOutcome | VaultOperationStale,
      OAuthFailure | VaultStorageFailure
    >
  >;
  hasRemoteCredentials(): boolean;
  credentialReadiness(): ProviderCredentialReadiness;
  hydrateMultiDeviceState(
    round?: ProviderRosterRound,
  ): Promise<
    Result<RosterHydrationOutcome, OAuthFailure | VaultStorageFailure>
  >;
  initDeviceIdentity(): Promise<
    Result<DeviceIdentityInitializationSnapshot, VaultStorageFailure>
  >;
  loadDb(): Promise<void>;
  updateStoredProviders<E>(
    update: ProviderSnapshotUpdate<E>,
  ): Promise<Result<ProviderPersistenceOutcome, VaultStorageFailure | E>>;
  providerWasmArgs(provider: StorageProvider): NookStorageConnection;
  raceStorageTimeout<T, E = VaultStorageFailure>(
    request: StorageTimeoutRace<T, E>,
  ): Promise<Result<T, E | VaultStorageFailure>>;
  assessVaultConnectStatus(
    args: NookStorageConnection,
  ): Promise<Result<VaultAccessStatus, VaultStorageFailure>>;
  refreshLocalVaultCatalog(): Promise<
    Result<LocalVaultCatalog, VaultStorageFailure>
  >;
  refreshReplacementConflicts(): Promise<
    Result<ProjectionConflictRefreshSnapshot, VaultStorageFailure>
  >;
  refreshSecretsFromSession(): Promise<
    Result<SecretPageRefreshSnapshot, VaultStorageFailure>
  >;
  runFanOutSyncAfterLocalSave(): Promise<
    Result<LocalSaveFanOutOutcome, VaultStorageFailure>
  >;
  runFanOutSyncToProviders(
    visibility: ProviderSyncVisibility,
  ): Promise<VaultSynchronizationResult>;
  flushRemoteEventOutboxNow(
    request: EventOutboxRequest,
  ): Promise<Result<EventOutboxFlushOutcome, VaultStorageFailure>>;
  removeProvider(
    providerId: string,
  ): Promise<Result<ProviderRemovalOutcome, VaultStorageFailure>>;
  ensureProviderSaved(
    attempt?: FirstCloudConnection,
  ): Promise<Result<ProviderSaveOutcome, VaultStorageFailure>>;
  showSuccess(message: string): void;
  stagedProviderLabel(): string;
  stagedRemoteStorageArgs(): StagedRemoteStorage;
  stopVaultSync(): void;
  syncActiveVaultStoreIdToAuth(): Promise<
    Result<ActiveVaultAuthSyncOutcome, VaultStorageFailure>
  >;
  syncFromStorage(
    freshness: ProviderSyncFreshness,
  ): Promise<VaultSynchronizationResult>;
  syncFromSyncProviders(
    request: SyncFromProvidersRequest,
  ): Promise<VaultSynchronizationResult>;
  syncProviderById(
    request: ProviderSyncRequest,
  ): Promise<Result<ProviderSyncOutcome, VaultStorageFailure | OAuthFailure>>;
  updateProviderSyncMetadata(
    request: ProviderSyncMetadataRequest,
  ): Promise<Result<ProviderSyncMetadataUpdateOutcome, VaultStorageFailure>>;
  wasmStorageArgs(): Result<NookStorageConnection, VaultStorageFailure>;
}

export type SyncActionsContext = SyncProviderFields &
  SyncRuntimeFields &
  SyncSessionFields &
  SyncStateFields &
  SyncActionPorts;

export type ArchitectureActionsContext = Pick<
  VaultProviderState,
  | "draftDeviceMode"
  | "draftReplicationType"
  | "draftVaultType"
  | "vaultArchitecture"
> &
  Pick<VaultSessionState, "hasManager" | "admitManager"> & {
    errorMsg: string;
    t(request: TranslationRequest): string;
    architectureSecretCreationAllowed: boolean;
    enqueueStorage<T, E = VaultStorageFailure>(
      operation: () => Result<T, E> | Promise<Result<T, E>>,
    ): Promise<Result<T, E | VaultStorageFailure>>;
    replaceVaultArchitecture(architecture: VaultArchitecture): void;
  };

export type SessionActionsContext = Pick<VaultRuntimeState, "errorMsg"> &
  Pick<VaultUiState, "workspaceSection"> &
  Pick<VaultProviderState, "localLoginPreparation" | "vaultArchitecture"> &
  Pick<
    VaultSessionState,
    | "awaitingJoinApproval"
    | "issuedEnrollment"
    | "receivedVaultAccess"
    | "guidedKeyringJoin"
    | "guidedKeyringInvite"
    | "clearPendingDriveInvite"
    | "enrollmentJoinRevision"
    | "isAuthenticated"
    | "joinEnrollmentPrompt"
    | "hasManager"
    | "admitManager"
    | "pendingJoins"
    | "sessionExpiredByIdle"
    | "sessionEpoch"
    | "vaultMembers"
  > &
  Pick<
    VaultSecretsState,
    | "secretPageOffset"
    | "clearSecretTypeFilter"
    | "secretQuery"
    | "secretTotal"
    | "secretTypeFilter"
    | "secrets"
  > &
  Pick<
    VaultSentinelState,
    | "sentinelCeremonyPrompt"
    | "clearSentinelGenesisStore"
    | "sentinelGenesisDeliveries"
    | "sentinelGenesisParticipantCount"
    | "sentinelGenesisParticipants"
    | "sentinelGenesisPhase"
    | "sentinelGenesisRequest"
    | "sentinelGenesisTarget"
    | "selectSentinelGenesisStore"
    | "sentinelStoredDeliveries"
    | "sentinelUnlockRequest"
    | "sentinelUnlockSession"
    | "sentinelUnlockStatus"
  > &
  Pick<VaultSyncState, "clearProjectionConflicts"> & {
    secretPageGeneration: number;
    secretPageRequestOffset: number;
    enqueueStorage<T, E = VaultStorageFailure>(
      operation: () => Result<T, E> | Promise<Result<T, E>>,
    ): Promise<Result<T, E | VaultStorageFailure>>;
    publishExtensionEventLogUpdate(): Promise<
      Result<ExtensionEventLogPublicationSnapshot, VaultStorageFailure>
    >;
    refreshSecretsFromSession(): Promise<
      Result<
        SecretPageRefreshSnapshot | VaultOperationStale,
        VaultStorageFailure
      >
    >;
    t(request: TranslationRequest): string;
    refreshVaultArchitectureFromManager(): Result<
      VaultArchitectureRefreshSnapshot,
      VaultStorageFailure
    >;
    resetVaultSessionState(resetManager?: boolean): void;
    stopIdleSessionTracking(): void;
    stopVaultSync(): void;
  };

export type UiActionsContext = Pick<
  VaultRuntimeState,
  "errorMsg" | "isSaving"
> &
  Pick<VaultSessionState, "hasManager" | "admitManager"> &
  Pick<VaultUiState, "helpOpen" | "accessCheckOpen" | "workspaceSection"> & {
    localDataDeletionStarted: boolean;
    cancelAddProvider(): void;
    cancelProviderSetup(): void;
    clearUnlockedSession(resetManager?: boolean): void;
    dismissSuccess(): void;
    enqueueStorage<T, E = VaultStorageFailure>(
      operation: () => Result<T, E> | Promise<Result<T, E>>,
    ): Promise<Result<T, E | VaultStorageFailure>>;
    refreshDeviceState(): Promise<VaultSynchronizationResult>;
    refreshLocalVaultCatalog(): Promise<
      Result<LocalVaultCatalog, VaultStorageFailure>
    >;
    stopIdleSessionTracking(): void;
    stopVaultSync(): void;
    t(request: TranslationRequest): string;
    waitForStorageChain(): Promise<void>;
  };
