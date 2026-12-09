import { StorageProviderPresentation } from "$lib/auth/providers";
import { VaultDiscoveryTimeout } from "$lib/vault/vault-discovery-timeout";
import { err, type Result } from "neverthrow";
import {
  VaultStorageFailure,
  VaultStorageFailureKind,
} from "$lib/runtime/storage-failure";
import type { OAuthFailure } from "$lib/auth/oauth-failure";
import type { VaultOperationStale } from "$lib/runtime/vault-operation-stale";
import type {
  NookStorageConnection,
  ProviderCredentialReadiness,
} from "$app-wasm";
import {
  DeviceProtectionStatus,
  NookManualProviderSyncState,
  VaultEditDecision,
  provider_label_by_id,
  configured_vault_resolve_error_message,
  configured_vault_translate_with_replacements,
} from "$app-wasm";
import {
  activeVaultScope,
  unselectedVaultScope,
  type StorageProvider,
} from "$lib/auth/providers";
import { SerialOperationQueue } from "$lib/runtime/serial-operation-queue";
import {
  type LocalDataStorageOperation,
  browserDataLifecycle,
} from "$lib/runtime/browser-data";
import * as localeActions from "$lib/vault/locale";
import * as oauthActions from "$lib/vault/oauth";
import * as providersActions from "$lib/vault/providers.svelte";
import { VaultLifecycleState } from "$lib/vault/state/lifecycle.svelte";
import { WorkspaceSection } from "$lib/vault/state/ui.svelte";
import {
  ActiveVaultKind,
  type LocalProviderLookup,
  type StagedRemoteStorage,
} from "$lib/vault/state/provider.svelte";
import {
  TranslationMessage,
  type TranslationRequest,
} from "$lib/vault/translation";
import type {
  OAuthTokenFreshnessOutcome,
  ProviderActionsContext,
} from "$lib/vault/action-contexts";
import type { VaultState } from "$lib/vault.svelte";

export type VaultEditRestriction =
  | { decision: VaultEditDecision.Allowed }
  | {
      decision:
        | VaultEditDecision.BlockedSecurityConflict
        | VaultEditDecision.BlockedByArchitecture;
      reason: string;
    };

export enum SyncProviderLabelKind {
  Idle = "idle",
  Active = "active",
}

export enum LocalFolderBackupDirectorySelectionOutcome {
  Selected = "selected",
}

export type SyncProviderLabel =
  | { kind: SyncProviderLabelKind.Idle }
  | { kind: SyncProviderLabelKind.Active; label: string };

interface StorageTimeoutRace<T, E> {
  readonly promise: Promise<Result<T, E>>;
  readonly releaseLateValue: (value: T) => void;
}

interface StorageTimeoutCompletion<T, E> {
  readonly operation: Promise<Result<T, E>>;
  readonly releaseLateValue: (value: T) => void;
}

/** Shared runtime, provider, locale, and queue capabilities for the vault facade. */
export abstract class VaultRuntimeState extends VaultLifecycleState {
  private localDataStorageGeneration =
    browserDataLifecycle.captureLocalDataStorageGeneration();
  secretPageGeneration = 0;
  secretPageRequestOffset = 0;
  architectureSecretCreationAllowed = $state(true);
  private storageQueue = new SerialOperationQueue();
  localDataDeletionStarted = false;
  deviceAuthorizationInProgress = false;

  protected abstract providerActionsContext(): ProviderActionsContext;
  protected abstract completeVaultState(): VaultState;

  get editsBlocked(): boolean {
    return this.clientPolicy.edits_blocked(
      this.securityConflicts.length,
      this.architectureCanCreateSecret,
    );
  }

  get architectureCanCreateSecret(): boolean {
    return this.architectureSecretCreationAllowed;
  }

  get editRestriction(): VaultEditRestriction {
    const decision = this.clientPolicy.edit_block_reason(
      this.securityConflicts.length,
      this.architectureCanCreateSecret,
    );
    if (decision === VaultEditDecision.Allowed) return { decision };
    const reason = this.clientPolicy.edit_block_message(
      this.securityConflicts.length,
      this.architectureCanCreateSecret,
      this.translations,
      this.locale,
    );
    return { decision, reason };
  }

  get deviceKeyMissing(): boolean {
    return this.deviceProtectionStatus === DeviceProtectionStatus.Missing;
  }

  get deviceProtectionReady(): boolean {
    return this.deviceProtectionStatus === DeviceProtectionStatus.Unlocked;
  }

  /** An identity is in use here, as against setup or recovery: one of its
   * vaults is open, or it is unlocked with one of its pages open. */
  get identityInUse(): boolean {
    return (
      this.isAuthenticated ||
      (this.deviceProtectionReady &&
        this.identityPage !== WorkspaceSection.Identities)
    );
  }

  get syncProviderCount(): number {
    return this.syncProviders.length;
  }

  get syncingProviderLabel(): SyncProviderLabel {
    if (this.manualProviderSync.state === NookManualProviderSyncState.Idle) {
      return { kind: SyncProviderLabelKind.Idle };
    }
    const snapshotArgs: Parameters<typeof $state.snapshot>[0] = {
      providers: this.providers,
      activeVaultStoreId:
        this.activeVault.kind === ActiveVaultKind.Open
          ? activeVaultScope(this.activeVault.storeId)
          : unselectedVaultScope(),
    };
    return {
      kind: SyncProviderLabelKind.Active,
      label: provider_label_by_id(
        $state.snapshot(snapshotArgs),
        this.manualProviderSync.providerId,
      ),
    };
  }

  get isSyncActivityVisible(): boolean {
    return this.clientPolicy.is_sync_activity_visible(
      this.isFanOutSyncing,
      this.manualProviderSyncRunning,
      this.isSyncing,
      this.isSaving,
    );
  }

  enqueueStorage<T, E = VaultStorageFailure>(
    operation: () => Result<T, E> | Promise<Result<T, E>>,
  ): Promise<Result<T, E | VaultStorageFailure>> {
    const request: QueuedStorageOperation<T, E> = {
      operation,
      lockMode: "shared",
    };
    return this.enqueueStorageOperation(request);
  }

  /** Provider row mutations serialize with other tabs without changing the storage generation. */
  enqueueProviderWrite<T, E>(
    operation: () => Result<T, E> | Promise<Result<T, E>>,
  ): Promise<Result<T, E | VaultStorageFailure>> {
    const request: QueuedStorageOperation<T, E> = {
      operation,
      lockMode: "exclusive",
    };
    return this.enqueueStorageOperation(request);
  }

  private enqueueStorageOperation<T, E>({
    operation,
    lockMode,
  }: QueuedStorageOperation<T, E>): Promise<
    Result<T, E | VaultStorageFailure>
  > {
    if (this.localDataDeletionStarted)
      return Promise.resolve(
        err(new VaultStorageFailure(VaultStorageFailureKind.DeletionActive)),
      );
    const generation = this.localDataStorageGeneration;
    if (generation.isErr()) return Promise.resolve(err(generation.error));
    const storageOperation: LocalDataStorageOperation<T, E> = {
      generation: generation.value,
      operation,
      lockMode,
    };
    return this.storageQueue.enqueue(() =>
      browserDataLifecycle.runWithLocalDataStorageLock(storageOperation),
    );
  }

  enqueueExclusiveStorage<T, E = VaultStorageFailure>(
    operation: () => Result<T, E> | Promise<Result<T, E>>,
  ): Promise<Result<T, E | VaultStorageFailure>> {
    return this.storageQueue.enqueue(() =>
      browserDataLifecycle.runWithExclusiveLocalDataStorageLock(operation),
    );
  }

  waitForStorageChain(): Promise<void> {
    return this.storageQueue.onIdle();
  }

  adoptLocalDataStorageGeneration(): void {
    this.localDataStorageGeneration =
      browserDataLifecycle.captureLocalDataStorageGeneration();
  }

  private readonly storageOpTimeoutMs = 20_000;

  raceStorageTimeout<T, E = VaultStorageFailure>({
    promise,
    releaseLateValue,
  }: StorageTimeoutRace<T, E>): Promise<Result<T, E | VaultStorageFailure>> {
    const discoveryDeadline: ConstructorParameters<
      typeof VaultDiscoveryTimeout
    >[0] = {
      timeoutMs: this.storageOpTimeoutMs,
    };
    const discoveryCompletion: StorageTimeoutRace<T, E> = {
      promise,
      releaseLateValue,
    };
    const timeoutCompletion: StorageTimeoutCompletion<T, E> = {
      operation: discoveryCompletion.promise,
      releaseLateValue: discoveryCompletion.releaseLateValue,
    };
    return new VaultDiscoveryTimeout(discoveryDeadline).waitFor(
      timeoutCompletion,
    );
  }

  wasmStorageArgs(): Result<NookStorageConnection, VaultStorageFailure> {
    return new providersActions.VaultProviderActions(
      this.providerActionsContext(),
    ).wasmStorageArgs();
  }

  connectStorageArgs(): Result<NookStorageConnection, VaultStorageFailure> {
    return new providersActions.VaultProviderActions(
      this.providerActionsContext(),
    ).connectStorageArgs();
  }

  stagedRemoteStorageArgs(): StagedRemoteStorage {
    return new providersActions.VaultProviderActions(
      this.providerActionsContext(),
    ).stagedRemoteStorageArgs();
  }

  stagedProviderLabel(): string {
    return new providersActions.VaultProviderActions(
      this.providerActionsContext(),
    ).stagedProviderLabel();
  }

  hasRemoteCredentials(): boolean {
    return new providersActions.VaultProviderActions(
      this.providerActionsContext(),
    ).hasRemoteProviderCredentials();
  }

  credentialReadiness(): ProviderCredentialReadiness {
    return new providersActions.VaultProviderActions(
      this.providerActionsContext(),
    ).credentialReadiness();
  }

  async ensureOAuthTokensFresh(): Promise<
    Result<
      OAuthTokenFreshnessOutcome | VaultOperationStale,
      OAuthFailure | VaultStorageFailure
    >
  > {
    return new oauthActions.VaultOAuthActions(
      this.completeVaultState(),
    ).ensureOAuthTokensFresh();
  }

  async chooseLocalFolderBackupDirectory(): Promise<
    Result<LocalFolderBackupDirectorySelectionOutcome, VaultStorageFailure>
  > {
    const selection = await new providersActions.ProviderSelectionActions(
      this.providerActionsContext(),
    ).chooseLocalFolder();
    return selection.map(
      () => LocalFolderBackupDirectorySelectionOutcome.Selected,
    );
  }

  refreshLocalFolderBackupSupport(): void {
    return new providersActions.ProviderSelectionActions(
      this.providerActionsContext(),
    ).refreshLocalFolderBackupSupport();
  }

  dismissSuccess() {
    this.cancelSuccessDismissTimer();
    this.successMsg = "";
  }

  dismissError() {
    this.errorMsg = "";
  }

  showSuccess(message: string) {
    this.dismissSuccess();
    this.successMsg = message;
    this.scheduleSuccessDismiss(setTimeout(() => this.dismissSuccess(), 5000));
  }

  get localProvider(): LocalProviderLookup {
    return new providersActions.ProviderSelectionActions(
      this.providerActionsContext(),
    ).localProvider();
  }

  get activeVaultProviders(): StorageProvider[] {
    return new providersActions.ProviderSelectionActions(
      this.providerActionsContext(),
    ).activeProviders();
  }

  get syncProviders(): StorageProvider[] {
    return new providersActions.ProviderSelectionActions(
      this.providerActionsContext(),
    ).syncProviders();
  }

  get hasMultipleLocalVaults(): boolean {
    return this.localVaults.length > 1;
  }

  get showLoginVaultPicker(): boolean {
    return new providersActions.ProviderSelectionActions(
      this.providerActionsContext(),
    ).showLoginVaultPicker();
  }

  providerWasmArgs(provider: StorageProvider): NookStorageConnection {
    return new StorageProviderPresentation(
      $state.snapshot(provider),
    ).storageArgs();
  }

  async updateLocale(request: localeActions.LocaleUpdate) {
    return new localeActions.VaultLocaleActions(
      this.completeVaultState(),
    ).updateLocale(request);
  }

  resolveErrorMessage(message: string): string {
    return configured_vault_resolve_error_message(
      this.translations,
      this.locale,
      message,
    );
  }

  t = (request: TranslationRequest): string => {
    const entries = Object.entries(
      new TranslationMessage(request).translationReplacements(),
    );
    return configured_vault_translate_with_replacements(
      this.translations,
      this.locale,
      new TranslationMessage(request).translationKey(),
      entries.map(([name]) => name),
      entries.map(([, value]) => value),
    );
  };
}

type QueuedStorageOperation<T, E> = {
  readonly operation: () => Result<T, E> | Promise<Result<T, E>>;
  readonly lockMode: LockMode;
};
