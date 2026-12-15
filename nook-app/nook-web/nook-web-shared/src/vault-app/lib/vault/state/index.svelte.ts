import { VaultProviderState } from "./provider.svelte";
import { VaultRuntimeState } from "./runtime.svelte";
import { VaultSecretsState } from "./secrets.svelte";
import { VaultSentinelState } from "./sentinel.svelte";
import { VaultSessionState } from "./session.svelte";
import { VaultSyncState } from "./sync.svelte";
import { VaultUiState } from "./ui.svelte";

type VaultStateSlice =
  | VaultRuntimeState
  | VaultUiState
  | VaultProviderState
  | VaultSessionState
  | VaultSecretsState
  | VaultSentinelState
  | VaultSyncState;

type VaultStateDelegation<State extends VaultStateSlice> = {
  readonly target: VaultStateSlicesImplementation;
  readonly state: State;
  readonly keys: readonly (keyof State)[];
};

const runtimeKeys = [
  "browserLocale",
  "clientPolicy",
  "runtimeConfig",
  "locale",
  "translations",
  "errorMsg",
  "errorMsgRevision",
  "recordScheduledSyncInvalidationAlert",
  "clearScheduledSyncInvalidationAlert",
  "successMsg",
  "isVerifying",
  "providerConnectionPhase",
  "isSaving",
  "isInitializing",
] as const satisfies readonly (keyof VaultRuntimeState)[];

const uiKeys = [
  "workspaceSection",
  "keyringTransitionPending",
  "helpOpen",
  "accessCheckOpen",
  "firstRun",
  "firstRunExtension",
  "firstRunEmptyDriveToken",
  "joinICloudSignIn",
  "inviteKeyRequest",
  "s3KeyFormRequest",
  "keyringPage",
  "deviceInviteOrigin",
  "providerAddReturn",
  "firstRunPlace",
  "firstRunSyncSource",
  "firstRunJoin",
  "newKeyring",
  "newKeyringName",
  "vaultPanelStoreId",
  "unlockReturn",
  "keyringRecoveryOpen",
  "keyringDirectory",
  "keyringJoin",
  "keyringRecovery",
] as const satisfies readonly (keyof VaultUiState)[];

const providerKeys = [
  "providers",
  "providersLoaded",
  "localVaults",
  "localVaultCatalog",
  "activeVault",
  "openActiveVault",
  "hasActiveVaultStore",
  "clearActiveVaultStore",
  "selectedLoginVault",
  "selectLoginVault",
  "hasSelectedLoginVaultStore",
  "clearSelectedLoginVaultStore",
  "localVaultPresent",
  "localLoginPreparation",
  "loginSetup",
  "activateLoginSetup",
  "clearLoginSetup",
  "keyringRecoveryActive",
  "remoteVaultChoices",
  "addProviderOpen",
  "providerDraft",
  "stageProviderDraft",
  "useThisBrowser",
  "forgetDraftCredentials",
  "localVaultPresence",
  "localFolderBackupSupported",
  "vaultArchitecture",
  "draftDeviceMode",
  "draftVaultType",
  "draftReplicationType",
  "clearKeyringProviderSession",
  "googleOAuthBusy",
  "icloudOAuthPreparing",
  "icloudOAuthReady",
  "icloudOAuthBusy",
] as const satisfies readonly (keyof VaultProviderState)[];

const sessionKeys = [
  "managerSession",
  "hasManager",
  "admitManager",
  "openManager",
  "deviceProtectionStatus",
  "deviceProtectionLockedStatus",
  "isAuthenticated",
  "sessionEpoch",
  "sessionExpiredByIdle",
  "deviceId",
  "devicePublicKey",
  "pendingJoins",
  "vaultMembers",
  "joinEnrollmentPrompt",
  "awaitingJoinApproval",
  "isInviteBusy",
  "enrollmentCode",
  "issuedEnrollment",
  "receivedVaultAccess",
  "guidedKeyringJoin",
  "guidedKeyringInvite",
  "enrollmentJoinRevision",
  "enrollmentIssueRevision",
  "pendingDriveInvite",
  "clearPendingDriveInvite",
  "prefillEnrollmentCode",
  "enrollmentFromUrlPending",
  "loginEnrollmentCode",
  "clearManager",
] as const satisfies readonly (keyof VaultSessionState)[];

const secretsKeys = [
  "secrets",
  "secretTotal",
  "secretPageOffset",
  "secretPageSize",
  "secretQuery",
  "secretSection",
  "secretTypeFilter",
  "selectSecretSection",
  "clearSecretTypeFilter",
] as const satisfies readonly (keyof VaultSecretsState)[];

const sentinelKeys = [
  "sentinelGenesisPhase",
  "sentinelGenesisRequest",
  "sentinelGenesisParticipantCount",
  "sentinelGenesisParticipants",
  "sentinelGenesisDeliveries",
  "sentinelGenesisTarget",
  "selectSentinelGenesisStore",
  "clearSentinelGenesisStore",
  "sentinelCeremonyPrompt",
  "sentinelUnlockStatus",
  "sentinelUnlockRequest",
  "sentinelUnlockSession",
  "sentinelStoredDeliveries",
] as const satisfies readonly (keyof VaultSentinelState)[];

const syncKeys = [
  "lastSync",
  "markSynced",
  "isSyncing",
  "manualProviderSync",
  "manualProviderSyncRunning",
  "beginManualProviderSync",
  "clearSyncingProvider",
  "isFanOutSyncing",
  "replacementConflicts",
  "projectionConflictSnapshot",
  "securityConflicts",
  "replaceProjectionConflicts",
  "clearProjectionConflicts",
  "stageSecurityConflictForTesting",
] as const satisfies readonly (keyof VaultSyncState)[];

class VaultStateSlicesImplementation {
  declare browserLocale: VaultRuntimeState["browserLocale"];
  declare clientPolicy: VaultRuntimeState["clientPolicy"];
  declare runtimeConfig: VaultRuntimeState["runtimeConfig"];
  declare locale: VaultRuntimeState["locale"];
  declare translations: VaultRuntimeState["translations"];
  declare errorMsg: VaultRuntimeState["errorMsg"];
  declare readonly errorMsgRevision: VaultRuntimeState["errorMsgRevision"];
  declare recordScheduledSyncInvalidationAlert: VaultRuntimeState["recordScheduledSyncInvalidationAlert"];
  declare clearScheduledSyncInvalidationAlert: VaultRuntimeState["clearScheduledSyncInvalidationAlert"];
  declare successMsg: VaultRuntimeState["successMsg"];
  declare isVerifying: VaultRuntimeState["isVerifying"];
  declare providerConnectionPhase: VaultRuntimeState["providerConnectionPhase"];
  declare isSaving: VaultRuntimeState["isSaving"];
  declare isInitializing: VaultRuntimeState["isInitializing"];

  declare workspaceSection: VaultUiState["workspaceSection"];
  declare keyringTransitionPending: VaultUiState["keyringTransitionPending"];
  declare helpOpen: VaultUiState["helpOpen"];
  declare accessCheckOpen: VaultUiState["accessCheckOpen"];
  declare firstRun: VaultUiState["firstRun"];
  declare firstRunExtension: VaultUiState["firstRunExtension"];
  declare firstRunEmptyDriveToken: VaultUiState["firstRunEmptyDriveToken"];
  declare joinICloudSignIn: VaultUiState["joinICloudSignIn"];
  declare inviteKeyRequest: VaultUiState["inviteKeyRequest"];
  declare s3KeyFormRequest: VaultUiState["s3KeyFormRequest"];
  declare keyringPage: VaultUiState["keyringPage"];
  declare deviceInviteOrigin: VaultUiState["deviceInviteOrigin"];
  declare providerAddReturn: VaultUiState["providerAddReturn"];
  declare firstRunPlace: VaultUiState["firstRunPlace"];
  declare firstRunSyncSource: VaultUiState["firstRunSyncSource"];
  declare firstRunJoin: VaultUiState["firstRunJoin"];
  declare newKeyring: VaultUiState["newKeyring"];
  declare newKeyringName: VaultUiState["newKeyringName"];
  declare vaultPanelStoreId: VaultUiState["vaultPanelStoreId"];
  declare readonly unlockReturn: VaultUiState["unlockReturn"];
  declare keyringRecoveryOpen: VaultUiState["keyringRecoveryOpen"];
  declare keyringDirectory: VaultUiState["keyringDirectory"];
  declare keyringJoin: VaultUiState["keyringJoin"];
  declare keyringRecovery: VaultUiState["keyringRecovery"];

  declare providers: VaultProviderState["providers"];
  declare providersLoaded: VaultProviderState["providersLoaded"];
  declare localVaults: VaultProviderState["localVaults"];
  declare readonly localVaultCatalog: VaultProviderState["localVaultCatalog"];
  declare readonly activeVault: VaultProviderState["activeVault"];
  declare openActiveVault: VaultProviderState["openActiveVault"];
  declare readonly hasActiveVaultStore: VaultProviderState["hasActiveVaultStore"];
  declare clearActiveVaultStore: VaultProviderState["clearActiveVaultStore"];
  declare readonly selectedLoginVault: VaultProviderState["selectedLoginVault"];
  declare selectLoginVault: VaultProviderState["selectLoginVault"];
  declare readonly hasSelectedLoginVaultStore: VaultProviderState["hasSelectedLoginVaultStore"];
  declare clearSelectedLoginVaultStore: VaultProviderState["clearSelectedLoginVaultStore"];
  declare localVaultPresent: VaultProviderState["localVaultPresent"];
  declare localLoginPreparation: VaultProviderState["localLoginPreparation"];
  declare readonly loginSetup: VaultProviderState["loginSetup"];
  declare activateLoginSetup: VaultProviderState["activateLoginSetup"];
  declare clearLoginSetup: VaultProviderState["clearLoginSetup"];
  declare keyringRecoveryActive: VaultProviderState["keyringRecoveryActive"];
  declare remoteVaultChoices: VaultProviderState["remoteVaultChoices"];
  declare addProviderOpen: VaultProviderState["addProviderOpen"];
  declare readonly providerDraft: VaultProviderState["providerDraft"];
  declare stageProviderDraft: VaultProviderState["stageProviderDraft"];
  declare useThisBrowser: VaultProviderState["useThisBrowser"];
  declare forgetDraftCredentials: VaultProviderState["forgetDraftCredentials"];
  declare readonly localVaultPresence: VaultProviderState["localVaultPresence"];
  declare localFolderBackupSupported: VaultProviderState["localFolderBackupSupported"];
  declare vaultArchitecture: VaultProviderState["vaultArchitecture"];
  declare draftDeviceMode: VaultProviderState["draftDeviceMode"];
  declare draftVaultType: VaultProviderState["draftVaultType"];
  declare draftReplicationType: VaultProviderState["draftReplicationType"];
  declare clearKeyringProviderSession: VaultProviderState["clearKeyringProviderSession"];
  declare googleOAuthBusy: VaultProviderState["googleOAuthBusy"];
  declare icloudOAuthPreparing: VaultProviderState["icloudOAuthPreparing"];
  declare icloudOAuthReady: VaultProviderState["icloudOAuthReady"];
  declare icloudOAuthBusy: VaultProviderState["icloudOAuthBusy"];

  declare readonly managerSession: VaultSessionState["managerSession"];
  declare readonly hasManager: VaultSessionState["hasManager"];
  declare admitManager: VaultSessionState["admitManager"];
  declare openManager: VaultSessionState["openManager"];
  declare deviceProtectionStatus: VaultSessionState["deviceProtectionStatus"];
  declare deviceProtectionLockedStatus: VaultSessionState["deviceProtectionLockedStatus"];
  declare isAuthenticated: VaultSessionState["isAuthenticated"];
  declare sessionEpoch: VaultSessionState["sessionEpoch"];
  declare sessionExpiredByIdle: VaultSessionState["sessionExpiredByIdle"];
  declare deviceId: VaultSessionState["deviceId"];
  declare devicePublicKey: VaultSessionState["devicePublicKey"];
  declare pendingJoins: VaultSessionState["pendingJoins"];
  declare vaultMembers: VaultSessionState["vaultMembers"];
  declare joinEnrollmentPrompt: VaultSessionState["joinEnrollmentPrompt"];
  declare awaitingJoinApproval: VaultSessionState["awaitingJoinApproval"];
  declare isInviteBusy: VaultSessionState["isInviteBusy"];
  declare enrollmentIssueRevision: VaultSessionState["enrollmentIssueRevision"];
  declare enrollmentJoinRevision: VaultSessionState["enrollmentJoinRevision"];
  declare guidedKeyringInvite: VaultSessionState["guidedKeyringInvite"];
  declare guidedKeyringJoin: VaultSessionState["guidedKeyringJoin"];
  declare receivedVaultAccess: VaultSessionState["receivedVaultAccess"];
  declare issuedEnrollment: VaultSessionState["issuedEnrollment"];
  declare readonly enrollmentCode: VaultSessionState["enrollmentCode"];
  declare clearPendingDriveInvite: VaultSessionState["clearPendingDriveInvite"];
  declare pendingDriveInvite: VaultSessionState["pendingDriveInvite"];
  declare prefillEnrollmentCode: VaultSessionState["prefillEnrollmentCode"];
  declare enrollmentFromUrlPending: VaultSessionState["enrollmentFromUrlPending"];
  declare loginEnrollmentCode: VaultSessionState["loginEnrollmentCode"];
  declare clearManager: VaultSessionState["clearManager"];

  declare secrets: VaultSecretsState["secrets"];
  declare secretTotal: VaultSecretsState["secretTotal"];
  declare secretPageOffset: VaultSecretsState["secretPageOffset"];
  declare secretPageSize: VaultSecretsState["secretPageSize"];
  declare secretQuery: VaultSecretsState["secretQuery"];
  declare secretSection: VaultSecretsState["secretSection"];
  declare secretTypeFilter: VaultSecretsState["secretTypeFilter"];
  declare selectSecretSection: VaultSecretsState["selectSecretSection"];
  declare clearSecretTypeFilter: VaultSecretsState["clearSecretTypeFilter"];

  declare sentinelGenesisPhase: VaultSentinelState["sentinelGenesisPhase"];
  declare sentinelGenesisRequest: VaultSentinelState["sentinelGenesisRequest"];
  declare sentinelGenesisParticipantCount: VaultSentinelState["sentinelGenesisParticipantCount"];
  declare sentinelGenesisParticipants: VaultSentinelState["sentinelGenesisParticipants"];
  declare sentinelGenesisDeliveries: VaultSentinelState["sentinelGenesisDeliveries"];
  declare readonly sentinelGenesisTarget: VaultSentinelState["sentinelGenesisTarget"];
  declare selectSentinelGenesisStore: VaultSentinelState["selectSentinelGenesisStore"];
  declare clearSentinelGenesisStore: VaultSentinelState["clearSentinelGenesisStore"];
  declare sentinelCeremonyPrompt: VaultSentinelState["sentinelCeremonyPrompt"];
  declare sentinelUnlockStatus: VaultSentinelState["sentinelUnlockStatus"];
  declare sentinelUnlockRequest: VaultSentinelState["sentinelUnlockRequest"];
  declare sentinelUnlockSession: VaultSentinelState["sentinelUnlockSession"];
  declare sentinelStoredDeliveries: VaultSentinelState["sentinelStoredDeliveries"];

  declare readonly lastSync: VaultSyncState["lastSync"];
  declare markSynced: VaultSyncState["markSynced"];
  declare isSyncing: VaultSyncState["isSyncing"];
  declare readonly manualProviderSync: VaultSyncState["manualProviderSync"];
  declare readonly manualProviderSyncRunning: VaultSyncState["manualProviderSyncRunning"];
  declare beginManualProviderSync: VaultSyncState["beginManualProviderSync"];
  declare clearSyncingProvider: VaultSyncState["clearSyncingProvider"];
  declare isFanOutSyncing: VaultSyncState["isFanOutSyncing"];
  declare readonly replacementConflicts: VaultSyncState["replacementConflicts"];
  declare readonly projectionConflictSnapshot: VaultSyncState["projectionConflictSnapshot"];
  declare readonly securityConflicts: VaultSyncState["securityConflicts"];
  declare replaceProjectionConflicts: VaultSyncState["replaceProjectionConflicts"];
  declare clearProjectionConflicts: VaultSyncState["clearProjectionConflicts"];
  declare stageSecurityConflictForTesting: VaultSyncState["stageSecurityConflictForTesting"];

  private delegateState<State extends VaultStateSlice>({
    target,
    state,
    keys,
  }: VaultStateDelegation<State>): void {
    for (const key of keys) {
      const member = state[key];
      if (typeof member === "function") {
        const defineOwnedMethodArgs: Parameters<
          typeof Object.defineProperty
        >[2] = {
          configurable: true,
          enumerable: true,
          writable: true,
          value: member.bind(state),
        };
        Object.defineProperty(target, key, defineOwnedMethodArgs);
        continue;
      }
      const definePropertyArgs: Parameters<typeof Object.defineProperty>[2] = {
        configurable: true,
        enumerable: true,
        get: () => state[key],
        set: (value: State[keyof State]) => {
          Reflect.set(state, key, value);
        },
      };
      Object.defineProperty(target, key, definePropertyArgs);
    }
  }

  constructor(runtimeState: VaultRuntimeState) {
    const delegateStateArgs: VaultStateDelegation<VaultRuntimeState> = {
      target: this,
      state: runtimeState,
      keys: runtimeKeys,
    };
    this.delegateState(delegateStateArgs);
    const delegateStateArgs2: VaultStateDelegation<VaultUiState> = {
      target: this,
      state: new VaultUiState(),
      keys: uiKeys,
    };
    this.delegateState(delegateStateArgs2);
    const delegateStateArgs3: VaultStateDelegation<VaultProviderState> = {
      target: this,
      state: new VaultProviderState(),
      keys: providerKeys,
    };
    this.delegateState(delegateStateArgs3);
    const delegateStateArgs4: VaultStateDelegation<VaultSessionState> = {
      target: this,
      state: new VaultSessionState(),
      keys: sessionKeys,
    };
    this.delegateState(delegateStateArgs4);
    const delegateStateArgs5: VaultStateDelegation<VaultSecretsState> = {
      target: this,
      state: new VaultSecretsState(),
      keys: secretsKeys,
    };
    this.delegateState(delegateStateArgs5);
    const delegateStateArgs6: VaultStateDelegation<VaultSentinelState> = {
      target: this,
      state: new VaultSentinelState(),
      keys: sentinelKeys,
    };
    this.delegateState(delegateStateArgs6);
    const delegateStateArgs7: VaultStateDelegation<VaultSyncState> = {
      target: this,
      state: new VaultSyncState(),
      keys: syncKeys,
    };
    this.delegateState(delegateStateArgs7);
  }
}

type VaultStateSlicesConstructor = {
  new (runtimeState: VaultRuntimeState): VaultStateSlicesImplementation;
};

export const VaultStateSlices: VaultStateSlicesConstructor =
  VaultStateSlicesImplementation;
