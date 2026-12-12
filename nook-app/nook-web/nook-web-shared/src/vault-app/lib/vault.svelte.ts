import type { ProviderRosterRound } from "$lib/vault/provider-roster-round.svelte";
import { ProviderSyncOutcome } from "$lib/vault/provider-sync.svelte";
import { FirstCloudConnection } from "$lib/vault/provider-connection-progress";
import { err, ok, type Result } from "neverthrow";
import { Effect } from "effect";
import type { VaultStorageFailure } from "$lib/runtime/storage-failure";
import type { OAuthFailure } from "$lib/auth/oauth-failure";
import { ExtensionSyncPublication } from "$lib/vault/sync-extension-bridge";
import {
  ProviderRowUpdate,
  type ProviderSnapshotUpdate,
} from "$lib/vault/provider-row-update";
import { KeyringProvidersHandOver } from "$lib/extension/keyring-providers";
import type { NookVaultSyncResult } from "$lib/nook";
import {
  DeviceIdentityInitializationMode,
  is_vault_session_locked,
  set_vault_session_locked,
  ProviderSyncFreshness,
  ProviderSyncVisibility,
  type NookSecretPage,
  type StartSentinelGenesisArgs,
  type StoreId,
} from "$app-wasm";
import type { ProviderKind } from "$lib/auth/providers";
import type { VaultArchitecture } from "$lib/vault/architecture-model";
import type {
  ProviderActionsContext,
  ProviderSyncMetadataRequest,
  ProviderSyncRequest,
  SyncFromProvidersRequest,
  NookStorageConnection,
} from "$lib/vault/action-contexts";
import * as providersActions from "$lib/vault/providers.svelte";
import * as localLoginActions from "$lib/vault/local-login";
import * as syncActions from "$lib/vault/sync.svelte";
import { VaultOAuthActions } from "$lib/vault/oauth";
import { I18N_KEYS } from "../../generated/i18n-keys";
import * as architectureActions from "$lib/vault/architecture";
import * as sessionActions from "$lib/vault/session";
import * as uiActions from "$lib/vault/ui";
import * as multiDeviceActions from "$lib/vault/multi-device";
import * as secretsActions from "$lib/vault/secrets";
import * as enrollmentActions from "$lib/vault/password-enrollment-flow";
import type { EnrollmentCodeIssueRequest } from "$lib/vault/password-enrollment-issue";
import * as sentinelUnlockActions from "$lib/vault/sentinel-unlock";
import * as idleSessionActions from "$lib/vault/idle-session";
import * as deviceProtectionActions from "$lib/vault/device-protection.svelte";
import * as lifecycleActions from "$lib/vault/lifecycle";
import * as sentinelGenesisActions from "$lib/vault/sentinel-genesis";
import {
  VaultSecretImportActions,
  type AuthenticatorMigrationImportInput,
  type BitwardenVaultImportInput,
  type CsvVaultImportInput,
  type OnePasswordVaultImportInput,
  type PasswordFileImportInput,
  type PasswordsVaultImportInput,
} from "$lib/vault/secret-imports.svelte";
import {
  VaultSecretMutationActions,
  type SecretCreationInput,
  type SecretDeletionInput,
  type SecretReplacementInput,
} from "$lib/vault/secret-mutations.svelte";
import { WorkspaceSection } from "$lib/vault/state/ui.svelte";
import { LoginSetupKind } from "$lib/vault/state/provider.svelte";
import type {
  EventOutboxRequest,
  EventOutboxTarget,
} from "$lib/vault/sync-operation-state";
import { VaultRuntimeState } from "$lib/vault/runtime-state.svelte";
import { IdentityControlModel } from "$lib/vault/identity-control.svelte";

export {
  SyncProviderLabelKind,
  type VaultEditRestriction,
} from "$lib/vault/runtime-state.svelte";

interface LocalVaultRenameRequest {
  readonly storeId: StoreId;
  readonly label: string;
}

interface SecretPageSelection {
  readonly query: string;
  readonly requestedOffset: number;
}

interface ConnectedSecretPage {
  readonly page: NookSecretPage;
  readonly query: string;
}

type EnrollmentCodeIssue = EnrollmentCodeIssueRequest;

type EnrollmentCodeConnectionInput = enrollmentActions.EnrollmentCodeConnection;

type AuthenticatorMigrationUriCollection = string[];

export class VaultState extends VaultRuntimeState {
  private readonly lifecycleActions =
    new lifecycleActions.VaultInitializationActions(this);
  private readonly architectureActions =
    new architectureActions.VaultArchitectureActions(this);
  private readonly localLoginActions = new localLoginActions.VaultLoginActions(
    this,
  );
  private readonly sentinelGenesisActions =
    new sentinelGenesisActions.SentinelGenesisActions(this);
  private readonly secretsActions = new secretsActions.VaultSecretActions(this);
  private readonly secretImportActions = new VaultSecretImportActions(
    this.secretsActions,
  );
  private readonly secretMutationActions = new VaultSecretMutationActions(
    this.secretsActions,
  );
  private readonly sessionActions = new sessionActions.VaultSessionActions(
    this,
  );
  private readonly idleSessionActions =
    new idleSessionActions.VaultIdleSessionActions(this);
  private readonly uiActions = new uiActions.VaultWorkspaceActions(this);
  private readonly multiDeviceActions =
    new multiDeviceActions.VaultDeviceActions(this);
  private readonly sentinelUnlockActions =
    new sentinelUnlockActions.SentinelUnlockActions(this);
  /** Identity-level devices, onboarding, and sync-provider mounts. */
  readonly identityControl = new IdentityControlModel(this);
  protected providerActionsContext(): ProviderActionsContext {
    return this;
  }

  protected completeVaultState(): VaultState {
    return this;
  }

  async init() {
    return this.lifecycleActions.init();
  }

  async initOnce() {
    return this.lifecycleActions.initOnce();
  }

  async continueInitializationAfterDeviceUnlock() {
    return this.lifecycleActions.continueInitializationAfterDeviceUnlock();
  }

  async initDeviceIdentity() {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return this.lifecycleActions.initDeviceIdentity({
      mode: DeviceIdentityInitializationMode.RequireCompletedAuthorization,
    });
  }

  replaceVaultArchitecture(architecture: VaultArchitecture): void {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return this.architectureActions.replaceVaultArchitecture({ architecture });
  }

  applyDraftVaultArchitecture() {
    return this.architectureActions.applyDraftVaultArchitecture();
  }

  refreshVaultArchitectureFromManager() {
    return this.architectureActions.refreshVaultArchitectureFromManager();
  }

  async refreshArchitectureSecretCreationAllowed() {
    return this.architectureActions.refreshArchitectureSecretCreationAllowed();
  }

  shouldAutoUnlock(): boolean {
    return this.clientPolicy.should_auto_unlock(
      is_vault_session_locked(),
      this.localVaultPresent,
      this.syncProviders.length,
      this.loginSetup.kind === LoginSetupKind.Active,
      this.addProviderOpen,
    );
  }

  /** Prepare login gate for local vault unlock with device keys. */
  async prepareLocalLogin(): Promise<void> {
    return this.localLoginActions.prepareLocalLogin();
  }

  /**
   * First-time setup: create an empty local vault secured by this device's keys.
   */
  async createLocalVaultWithDeviceKeys(label: string): Promise<void> {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return this.localLoginActions.createLocalVaultWithDeviceKeys({ label });
  }

  async startSentinelGenesis(args: StartSentinelGenesisArgs) {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return this.sentinelGenesisActions.start({
      args: $state.snapshot(args),
    });
  }

  async renameLocalVault({
    storeId,
    label,
  }: LocalVaultRenameRequest): Promise<void> {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return this.localLoginActions.renameLocalVaultLabel({ storeId, label });
  }

  /** Remove a vault from this browser only. */
  async removeLocalVault(storeId: StoreId): Promise<void> {
    const request: Parameters<
      typeof this.localLoginActions.removeLocalVault
    >[0] = { storeId };
    return this.localLoginActions.removeLocalVault(request);
  }

  async selectVaultForUnlock(
    storeId: StoreId,
  ): Promise<Result<StoreId, VaultStorageFailure | OAuthFailure>> {
    const request: Parameters<
      typeof this.localLoginActions.selectVaultForUnlock
    >[0] = { storeId };
    const selection = await Effect.runPromise(
      Effect.result(this.localLoginActions.selectVaultForUnlock(request)),
    );
    return selection._tag === "Failure"
      ? err(selection.failure)
      : ok(selection.success);
  }

  async reloadProvidersForActiveVault() {
    return this.localLoginActions.reloadProvidersForActiveVault();
  }

  async syncActiveVaultStoreIdToAuth() {
    return this.localLoginActions.syncActiveVaultStoreIdToAuth();
  }

  beginLoginVaultPicker() {
    return this.localLoginActions.beginLoginVaultPicker();
  }

  async chooseLoginVault(storeId: StoreId) {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return this.localLoginActions.chooseLoginVault({ storeId });
  }

  async refreshLocalVaultCatalog() {
    return this.localLoginActions.refreshLocalVaultCatalog();
  }

  /** Lock and open the login unlock step for another vault on this device. */
  async switchToVault(storeId: StoreId): Promise<void> {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return this.localLoginActions.switchToVault({ storeId });
  }

  lockDeviceProtection() {
    this.identityControl.forgetIdentity();
    return new deviceProtectionActions.DeviceProtectionActions(
      this,
    ).lockDeviceProtection();
  }

  async loadProviders(options: providersActions.ProviderLoadOptions) {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return new providersActions.VaultProviderActions(this).loadProviders({
      options,
    });
  }

  initializePristineDeviceProviders() {
    return new providersActions.VaultProviderActions(
      this,
    ).initializePristineDeviceProviders();
  }

  applyActiveProviderCredentials() {
    return new providersActions.ActiveProviderCredentialsActions(
      this,
    ).applyActiveProviderCredentials();
  }

  async persistProviders(opts: providersActions.ProviderPersistenceOptions) {
    const persistence: Parameters<
      providersActions.VaultProviderActions["persistProviders"]
    >[0] = { opts };
    const persisted = await new providersActions.VaultProviderActions(
      this,
    ).persistProviders(persistence);
    if (persisted.isErr()) return persisted;
    await this.publishKeyringProviders();
    return persisted;
  }

  async updateStoredProviders<E>(update: ProviderSnapshotUpdate<E>) {
    const saved = await new ProviderRowUpdate(this).apply(update);
    if (saved.isOk()) await this.publishKeyringProviders();
    return saved;
  }

  private async publishKeyringProviders(): Promise<void> {
    // The extension syncs through the keyring's providers too. The save
    // stands when the hand-over fails; the failure is shown.
    const handedOver = await new KeyringProvidersHandOver(this).deliver();
    if (handedOver.isErr())
      this.errorMsg = this.t(handedOver.error.translationKey);
  }

  beginProviderSetup(kind: ProviderKind) {
    const setup: Parameters<
      providersActions.VaultProviderActions["beginProviderSetup"]
    >[0] = { kind };
    return new providersActions.VaultProviderActions(this).beginProviderSetup(
      setup,
    );
  }

  beginKeyringRecovery() {
    this.keyringRecoveryActive = true;
    this.errorMsg = "";
  }

  cancelKeyringRecovery() {
    this.keyringRecoveryActive = false;
    this.errorMsg = "";
  }

  beginAddProvider() {
    return new providersActions.VaultProviderActions(this).beginAddProvider();
  }

  cancelAddProvider() {
    return new providersActions.VaultProviderActions(this).cancelAddProvider();
  }

  cancelProviderSetup() {
    return new providersActions.VaultProviderActions(
      this,
    ).cancelProviderSetup();
  }

  async assessVaultConnectStatus(args: NookStorageConnection) {
    return new providersActions.VaultProviderActions(
      this,
      // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    ).assessVaultConnectStatus({
      args,
    });
  }

  /** Clear wasm session + login password preview so UI matches the active provider. */
  resetVaultSessionState(resetManager = true) {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return this.sessionActions.resetVaultSessionState({ resetManager });
  }

  ensureIdleSessionTracker() {
    return this.idleSessionActions.ensureIdleSessionTracker();
  }

  startIdleSessionTracking() {
    return this.idleSessionActions.startIdleSessionTracking();
  }

  stopIdleSessionTracking() {
    return this.idleSessionActions.stopIdleSessionTracking();
  }

  showIdleLockWarning() {
    return this.idleSessionActions.showIdleLockWarning();
  }

  lockVaultDueToIdle() {
    return this.idleSessionActions.lockVaultDueToIdle();
  }

  markVaultUnlocked() {
    return this.sessionActions.markVaultUnlocked();
  }

  clearUnlockedSession(resetManager = true) {
    this.identityControl.forgetIdentity();
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return this.sessionActions.clearUnlockedSession({ resetManager });
  }

  /** Drop a saved sync provider from this browser. Local vault row cannot be removed. */
  async removeProvider(
    id: string,
  ): Promise<
    Result<providersActions.ProviderRemovalOutcome, VaultStorageFailure>
  > {
    const removedRow = this.providers.find((provider) => provider.id === id);
    const removal: Parameters<
      providersActions.VaultProviderActions["removeProvider"]
    >[0] = { id };
    const removed = await new providersActions.VaultProviderActions(
      this,
    ).removeProvider(removal);
    if (removed.isErr() || !removedRow || !this.isAuthenticated) return removed;
    const unmounted = await this.identityControl.unmount(removedRow);
    if (unmounted.isErr()) return err(unmounted.error);
    return removed;
  }

  async ensureProviderSaved(attempt?: FirstCloudConnection) {
    const persistence = new providersActions.ProviderPersistenceActions(this);
    if (!attempt) return persistence.ensureProviderSaved();
    const request: NonNullable<
      Parameters<typeof persistence.ensureProviderSaved>[0]
    > = {
      draft: this.providerDraft,
      existing: false,
      current: attempt.current,
      newMountId: attempt.mountId,
    };
    return persistence.ensureProviderSaved(request);
  }

  async saveProviderForAddedIdentity(identityId: string) {
    const persistence = new providersActions.ProviderPersistenceActions(this);
    const request: Parameters<
      typeof persistence.saveProviderForAddedIdentity
    >[0] = { identityId };
    return persistence.saveProviderForAddedIdentity(request);
  }

  startVaultSync() {
    return new syncActions.VaultSyncActions(this).startVaultSync();
  }

  stopVaultSync() {
    return new syncActions.VaultSyncActions(this).stopVaultSync();
  }

  applyVaultSyncResult(result: NookVaultSyncResult) {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return new syncActions.VaultSyncRuntimeActions(this).applyVaultSyncResult({
      result,
    });
  }

  /**
   * Read multi-device state + unlock mode from the wasm manager.
   *
   * Async because every call into the wasm manager (even sync `&self`
   * methods) shares the same wasm-bindgen borrow with in-flight async
   * `&mut self` calls like `sync_vault_from_storage`. Routing through
   * `enqueueStorage` guarantees these reads observe a quiescent
   * manager rather than racing it.
   */
  async hydrateMultiDeviceState(
    round?: ProviderRosterRound,
  ): Promise<syncActions.RosterHydrationResult> {
    const hydrated = await new syncActions.VaultSyncActions(
      this,
    ).hydrateMultiDeviceState(round);
    if (hydrated.isErr() || !this.isAuthenticated) return hydrated;
    const followed = await this.identityControl.followOpenVault();
    if (followed.isErr()) return err(followed.error);
    return hydrated;
  }

  async syncFromStorage(freshness: ProviderSyncFreshness) {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return new syncActions.VaultSyncActions(this).syncFromStorage({
      freshness,
    });
  }

  /** Pull local vault from every sync provider (background / manual refresh). */
  async syncFromSyncProviders(request: SyncFromProvidersRequest) {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return new syncActions.VaultSyncActions(this).syncFromSyncProviders({
      ...request,
    });
  }

  async manualSync() {
    return new syncActions.VaultSyncActions(this).manualSync();
  }

  /** Drive rejected the saved Google sign-in, so the error bar offers a new one. */
  get driveSignInExpired(): boolean {
    return (
      this.errorMsg !== "" &&
      this.errorMsg === this.t(I18N_KEYS.AuthStorageGoogleDriveSignInExpired)
    );
  }

  /** Sign the saved Drive folders in to Google again, then sync them. */
  async renewDriveSignIn(): Promise<void> {
    const renewed = await new VaultOAuthActions(this).renewDriveSignIns();
    if (renewed.isErr()) {
      this.errorMsg = this.t(renewed.error.translationKey);
      return;
    }
    this.dismissError();
    const synchronized = await this.manualSync();
    if (synchronized.isErr())
      this.errorMsg = this.t(synchronized.error.translationKey);
  }

  /** Sync local event log with one provider. */
  async syncProviderById(
    request: ProviderSyncRequest,
  ): Promise<syncActions.VaultSynchronizationResult> {
    // An explicit Sync on an interrupted mount must finish the original
    // publication. Its final, quiet pull already carries the checkpoint proof.
    if (
      !request.initialConnection &&
      request.visibility === ProviderSyncVisibility.Visible &&
      this.isAuthenticated &&
      this.syncProviders.some(
        (provider) =>
          provider.id === request.providerId &&
          provider.provider.type !== "local-folder" &&
          provider.syncCheckpoint.state === "neverSynced",
      )
    ) {
      if (
        this.isVerifying ||
        this.isSaving ||
        this.isInviteBusy ||
        this.loginSetup.kind === LoginSetupKind.Active
      )
        return ok(ProviderSyncOutcome.Skipped);
      const epoch = this.sessionEpoch;
      const options: ConstructorParameters<typeof FirstCloudConnection>[0] = {
        mountId: request.providerId,
        saved: true,
        current: () =>
          this.sessionEpoch === epoch &&
          this.isAuthenticated &&
          this.syncProviders.some(
            (provider) => provider.id === request.providerId,
          ),
      };
      const attempt = new FirstCloudConnection(options);
      await this.connectAndSyncStagedProvider(attempt);
      if (!attempt.current()) return ok(ProviderSyncOutcome.Skipped);
      return ok(
        attempt.complete
          ? ProviderSyncOutcome.Synced
          : ProviderSyncOutcome.FailureCaptured,
      );
    }
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return new syncActions.ProviderSyncActions(this).syncProviderById({
      ...request,
    });
  }

  fanOutSyncChain: Promise<void> = Promise.resolve();

  /** Push the local vault to every connected sync provider (after CRUD or manual sync). */
  async fanOutSyncToProviders(visibility: ProviderSyncVisibility) {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return new syncActions.VaultSyncActions(this).fanOutSyncToProviders({
      visibility,
    });
  }

  async runFanOutSyncToProviders(visibility: ProviderSyncVisibility) {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return new syncActions.VaultSyncActions(this).runFanOutSyncToProviders({
      visibility,
    });
  }

  async runFanOutSyncAfterLocalSave() {
    return new syncActions.VaultSyncActions(this).runFanOutSyncAfterLocalSave();
  }

  async publishExtensionEventLogUpdate() {
    return new ExtensionSyncPublication(
      this,
    ).publishExtensionEventLogUpdateForVault();
  }

  scheduleFanOutSyncAfterLocalSave(): void {
    void this.runFanOutSyncAfterLocalSave().then((synchronized) => {
      if (synchronized.isErr())
        this.errorMsg = this.t(synchronized.error.translationKey);
    });
  }

  eventOutboxTarget(
    request: EventOutboxRequest,
  ): Result<EventOutboxTarget, VaultStorageFailure> {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return new syncActions.VaultSyncActions(this).eventOutboxTarget({
      request,
    });
  }

  async updateProviderSyncMetadata(request: ProviderSyncMetadataRequest) {
    return new syncActions.VaultSyncActions(this).updateProviderSyncMetadata(
      request,
    );
  }

  async refreshReplacementConflicts() {
    return new syncActions.SyncConflictActions(
      this,
    ).refreshReplacementConflicts();
  }

  async resolveReplacementConflict(
    choice: syncActions.ReplacementConflictResolution,
  ): Promise<void> {
    return new syncActions.SyncConflictActions(this).resolveReplacementConflict(
      choice,
    );
  }

  /** Settings: connect a new sync provider and reconcile with local vault. */
  async connectAndSyncStagedProvider(
    attempt?: FirstCloudConnection,
  ): Promise<void> {
    const action = new providersActions.ProviderConnectionActions(this);
    if (attempt) {
      const request: NonNullable<
        Parameters<typeof action.connectAndSyncStagedProvider>[0]
      > = {
        attempt,
        beforeCheckpoint: async () =>
          this.reconcileProviderIdentity(attempt.current),
      };
      attempt.complete = await action.connectAndSyncStagedProvider(request);
      return;
    }
    const synced = await action.connectAndSyncStagedProvider();
    if (synced && this.isAuthenticated)
      await this.reconcileProviderIdentity(() => this.isAuthenticated);
  }

  private async reconcileProviderIdentity(
    current: () => boolean,
  ): Promise<boolean> {
    if (!current()) return false;
    const ensured = await this.identityControl.refresh();
    if (!current()) return false;
    if (ensured.isErr()) {
      this.errorMsg = this.t(ensured.error.translationKey);
      return false;
    }
    const mounted = await this.identityControl.syncWithMounts();
    if (!current()) return false;
    if (mounted.isErr()) {
      this.errorMsg = this.t(mounted.error.translationKey);
      return false;
    }
    return true;
  }

  async discoverStagedKeyrings() {
    return new providersActions.ProviderConnectionActions(
      this,
    ).discoverStagedKeyrings();
  }

  async listKeyringsForRecovery() {
    return new providersActions.ProviderConnectionActions(
      this,
    ).listKeyringsForRecovery();
  }

  /** Navigate to one page of the unified identity and vault workspace. */
  openSection(section: WorkspaceSection) {
    return this.uiActions.openSection(section);
  }

  async deleteLocalBrowserData(): Promise<void> {
    return this.uiActions.deleteLocalData();
  }

  async handleRemoteLocalBrowserDataDeletion() {
    return this.uiActions.handleRemoteLocalBrowserDataDeletion();
  }

  /** The person's lock: the page is kept so unlocking resumes it (the hub
   * resumes into the vault unlocked). */
  lockIdentity() {
    if (this.workspaceSection === WorkspaceSection.Identities)
      this.openSection(WorkspaceSection.Vault);
    this.lockVault();
  }

  /** The person locks only the identity key, from its card. */
  lockIdentityKey() {
    set_vault_session_locked(true);
    void this.lockDeviceProtection().then((locked) => {
      if (locked.isErr()) this.errorMsg = this.t(locked.error.translationKey);
    });
  }

  /** End the in-memory session and return to the login gate (encrypted vault + sync providers stay on disk). */
  lockVault() {
    this.beginLoginVaultPicker();
    return this.idleSessionActions.lockVault();
  }

  openHelp() {
    return this.uiActions.openHelp();
  }

  closeHelp() {
    return this.uiActions.closeHelp();
  }

  async refreshSecretsFromSession() {
    return this.secretsActions.refreshSecretsFromSession();
  }

  async loadSecretPage({ query, requestedOffset }: SecretPageSelection) {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return this.secretsActions.loadSecretPage({ query, requestedOffset });
  }

  applyConnectedSecretPage({ page, query }: ConnectedSecretPage) {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return this.secretsActions.applyConnectedSecretPage({ page, query });
  }

  async decryptSecret(id: string) {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return this.secretsActions.decryptSecret({ id });
  }

  async currentAuthenticatorCode(id: string) {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return this.secretsActions.currentAuthenticatorCode({ id });
  }

  async passkeyDetails(id: string) {
    const request: secretsActions.PasskeyDetailsRequest = { id };
    return this.secretsActions.passkeyDetails(request);
  }

  async secretHistory(id: string) {
    const request: secretsActions.SecretHistoryRequest = { id };
    return this.secretsActions.secretHistory(request);
  }

  async refreshDeviceState() {
    return this.multiDeviceActions.refreshDeviceState();
  }

  /** Refresh event-log joins from providers (manual sync + provider poll). */
  async refreshPendingJoinsFromProviders() {
    return this.multiDeviceActions.refreshPendingJoinsFromProviders();
  }

  async connectStagedProvider(): Promise<void> {
    return new providersActions.ProviderConnectionActions(
      this,
    ).connectStagedProvider();
  }

  async loadDb() {
    return new secretsActions.VaultConnectionActions(this).loadDb();
  }

  async promoteSessionVaultToLocalIfNeeded(): Promise<
    Result<providersActions.PromotedProviderSnapshot, VaultStorageFailure>
  > {
    return new providersActions.VaultProviderActions(
      this,
    ).promoteSessionVaultToLocalIfNeeded();
  }

  /**
   * Issue a one-time code that invites a new app into the current identity
   * through one of its mounts. The passphrase encrypts the code and is shared
   * separately; a member still approves the join.
   */
  async issueEnrollmentCode(issue: EnrollmentCodeIssue) {
    return new enrollmentActions.IdentityEnrollmentIssue(
      this,
    ).issueEnrollmentCode(issue);
  }

  clearEnrollmentCode() {
    return new enrollmentActions.PasswordEnrollmentActions(
      this,
    ).clearEnrollmentCode();
  }

  async refreshSentinelUnlockStatus() {
    return this.sentinelUnlockActions.refreshUnlockPresentation();
  }

  /**
   * Joining-side: parse an enrollment code, restore provider credentials, and
   * join the invited identity with the code's invite key.
   */
  async connectWithEnrollmentCode(
    connection: EnrollmentCodeConnectionInput,
  ): Promise<void> {
    return new enrollmentActions.PasswordEnrollmentActions(
      this,
    ).connectWithEnrollmentCode(connection);
  }

  async handleAddSecret(request: SecretCreationInput) {
    return this.secretMutationActions.handleAddSecret(request);
  }

  async handleBitwardenImport(request: BitwardenVaultImportInput) {
    return this.secretImportActions.handleBitwardenImport(request);
  }

  async handleKeePassXcImport(request: PasswordFileImportInput) {
    return this.secretImportActions.handleKeePassXcImport(request);
  }

  async handleLastPassImport(csv: string) {
    const request: CsvVaultImportInput = { csv };
    return this.secretImportActions.handleLastPassImport(request);
  }

  async handleKeeperImport(request: PasswordFileImportInput) {
    return this.secretImportActions.handleKeeperImport(request);
  }

  async handleOnePasswordImport(archive: Uint8Array) {
    const request: OnePasswordVaultImportInput = { archive };
    return this.secretImportActions.handleOnePasswordImport(request);
  }

  async handleApplePasswordsImport(exportBytes: Uint8Array) {
    const request: PasswordsVaultImportInput = { exportBytes };
    return this.secretImportActions.handleApplePasswordsImport(request);
  }

  async handleChromePasswordsImport(csv: string) {
    const request: CsvVaultImportInput = { csv };
    return this.secretImportActions.handleChromePasswordsImport(request);
  }

  async handleDashlaneImport(exportBytes: Uint8Array) {
    const request: PasswordsVaultImportInput = { exportBytes };
    return this.secretImportActions.handleDashlaneImport(request);
  }

  async handleGoogleAuthenticatorImport(
    migrationUris: AuthenticatorMigrationUriCollection,
  ) {
    const request: AuthenticatorMigrationImportInput = { migrationUris };
    return this.secretImportActions.handleGoogleAuthenticatorImport(request);
  }

  async handleProtonPassImport(request: PasswordFileImportInput) {
    return this.secretImportActions.handleProtonPassImport(request);
  }

  async flushRemoteEventOutboxNow(request: EventOutboxRequest) {
    // eslint-disable-next-line nook-typed-api/no-raw-object-arguments -- Existing call shape is preserved for this lint-only fix.
    return new syncActions.VaultSyncActions(this).flushRemoteEventOutboxNow({
      request,
    });
  }

  async handleDeleteSecret(id: string) {
    const request: SecretDeletionInput = { id };
    return this.secretMutationActions.handleDeleteSecret(request);
  }

  async handleReplaceSecret({ oldId, type, data }: SecretReplacementInput) {
    const request: SecretReplacementInput = { oldId, type, data };
    return this.secretMutationActions.handleReplaceSecret(request);
  }
}
