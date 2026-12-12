import { browserLogRuntime } from "$lib/runtime/log";
import { OperationFailure } from "$lib/runtime/storage-failure";
import { FirstRunKeyring } from "./first-run-keyring.svelte";
import { err, ok, type Result } from "neverthrow";
import {
  list_s3_vaults,
  provider_draft_credential_readiness,
  type FailureReport,
  type NookProviderSource,
  type NookRemoteSource,
  type S3Connection,
  type ProviderDraft,
  type ProviderIdentityChoice,
} from "$app-wasm";
import {
  WorkspacePath,
  WorkspaceRoute,
  WorkspaceRouteLookupKind,
} from "$lib/app/workspace-route";
import type { OAuthFailure } from "$lib/auth/oauth-failure";
import { googleOAuthSession } from "$lib/auth/google/oauth";
import {
  listedVaults,
  type ListedVaults,
} from "$lib/components/provider-vaults/drive-vault-inventory";
import { IdentityDecisionText } from "$lib/components/provider-vaults/identity-plan.svelte";
import { ProviderSetupKinds } from "$lib/vault/provider-setup-kinds";
import {
  DraftDriveSignInKind,
  DraftS3ConnectionKind,
  ProviderDraftReads,
  S3DraftReads,
} from "$lib/vault/provider-draft-reads";
import type { VaultState } from "$lib/vault.svelte";
import {
  FirstRunJoinKind,
  type IdentityJoinIntent,
} from "$lib/vault/identity-join-wait";
import {
  localIdentityAction,
  IdentityJoinActions,
  IdentityJoinAsked,
  IdentityPlanActions,
  IdentityPlanFailure,
  IdentityPlanFailureKind,
  type IdentityPlanRun,
} from "$lib/vault/identity-plan-actions";
import { VaultOAuthActions } from "$lib/vault/oauth";
import { DeviceProtectionActions } from "$lib/vault/device-protection.svelte";
import { LoginSetupKind } from "$lib/vault/state/provider.svelte";
import { ReceiverAccessSource } from "$lib/vault/state/session.svelte";
import type { ProviderKind } from "$lib/auth/providers";
import { ProviderPersistenceActions } from "$lib/vault/provider-persistence.svelte";
import { IdentityPages } from "$lib/vault/identity-pages";
import { IdentityDirectoryLoader } from "$lib/components/identities/identity-directory-loader.svelte";
import { IdentityDirectoryLoadKind } from "$lib/components/devices-access/identity-directory-view";
import {
  FirstRunPlace,
  FirstRunStage,
  FirstRunSyncSource,
  WorkspaceSection,
} from "$lib/vault/state/ui.svelte";
import { I18N_KEYS } from "../../../generated/i18n-keys";

/** Where first run lists keyrings from: the signed-in Google account, or an
 * S3 location, which is staged only once it lists. */
export type FirstRunProviderSource = Extract<
  NookRemoteSource,
  { accessToken: string } | { configuration: S3Connection }
>;

export type BackupSelection = {
  readonly identityId: string;
  readonly current: () => boolean;
};
export type BackupRestore = (selection: BackupSelection) => Promise<boolean>;

export type RecoveredBackup = {
  readonly binding: ProviderFolderBinding;
  readonly cloud: ProviderKind;
  readonly identityId: string;
  readonly current: () => boolean;
};

export enum FirstRunS3LocationKind {
  /** The picked provider is not a listed S3 location. */
  Absent = "absent",
  Shown = "shown",
}

/** The S3 location the Sync step names once it listed. */
export type FirstRunS3Location =
  | { readonly kind: FirstRunS3LocationKind.Absent }
  | {
      readonly kind: FirstRunS3LocationKind.Shown;
      readonly configuration: S3Connection;
    };

export enum FirstRunConnectionKind {
  NotConnected = "not-connected",
  Connected = "connected",
}

/** Whether the provider picked last can list: Google Drive once signed in,
 * S3 once its form connected. */
export type FirstRunConnection =
  | { readonly kind: FirstRunConnectionKind.NotConnected }
  | {
      readonly kind: FirstRunConnectionKind.Connected;
      readonly source: FirstRunProviderSource;
    };

export enum ProviderInventoryAction {
  List = "list",
  CreateRepository = "createRepository",
}

interface ProviderInventoryWarning {
  readonly provider: NookRemoteSource["kind"];
  readonly action: ProviderInventoryAction;
  readonly report: FailureReport;
}

/** Share only the provider kind with the log. The source itself contains credentials. */
export class ProviderInventoryDiagnostics {
  private static readonly log =
    browserLogRuntime.createLogger("provider-inventory");

  static record(warning: ProviderInventoryWarning): void {
    const request: Parameters<
      typeof ProviderInventoryDiagnostics.log.warnWithContext
    >[0] = {
      message: "provider inventory failed",
      serializedContext: JSON.stringify(warning),
    };
    ProviderInventoryDiagnostics.log.warnWithContext(request);
  }
}

export enum FirstRunInventoryKind {
  Loading = "loading",
  Loaded = "loaded",
  Failed = "failed",
}

/** One read of the sync provider's keyrings. */
export type FirstRunVaultRead =
  | {
      readonly kind: FirstRunInventoryKind.Loaded;
      readonly listing: ListedVaults;
    }
  | {
      readonly kind: FirstRunInventoryKind.Failed;
      /** Why, in the user's words: a message key Rust or the step picked. */
      readonly failure: string;
    };

/** What the Sync step knows about the sync provider's keyrings. */
export type FirstRunInventory =
  { readonly kind: FirstRunInventoryKind.Loading } | FirstRunVaultRead;

/** One identity a sync provider holds, and the provider it was read from. */
export type FirstRunIdentity = {
  readonly choice: ProviderIdentityChoice;
  readonly source: NookProviderSource;
};

/** The one action setup offers for an identity. */
export enum FirstRunIdentityAction {
  /** This browser's key is a member: bring the identity here and sync. */
  Continue = "continue",
  /** Not a member: ask its devices to let this browser in. */
  AskToJoin = "ask-to-join",
  /** A join was asked before: read its answer. */
  CheckJoin = "check-join",
}

/** An action picked for one listed identity. */
export type FirstRunIdentityRun = FirstRunIdentity & {
  readonly action: FirstRunIdentityAction;
};

/** The fresh identity took its name. */
enum FirstRunNamingOutcome {
  Named = "named",
}

/** The identity could not be named. */
class FirstRunNamingFailure {
  readonly translationKey = I18N_KEYS.FirstRunNameFailed;
}

/** The provider the new identity was named on, staged before its vault
 * was made on this browser. */
type FirstRunStagedProvider = {
  readonly source: FirstRunSyncSource;
  readonly draft: ProviderDraft;
};

/** Whether the named identity's provider is staged again to connect. */
enum FirstRunRestage {
  Staged = "staged",
  NothingStaged = "nothing-staged",
}

/** What connecting needed before the provider is saved. */
enum FirstRunProviderBinding {
  /** Google Drive's Nook folder is opened or created. */
  FolderBound = "folder-bound",
  /** An S3 location names everything already. */
  NothingToBind = "nothing-to-bind",
}

/** What the provider a keyring was just brought here through needs before
 * it is saved. */
export enum ProviderFolderBinding {
  /** Google Drive opens or creates its Nook folder. */
  DriveFolder = "drive-folder",
  /** An S3 location, a repository, or a picked folder names it already. */
  Named = "named",
}

/**
 * First-run setup, identity first: the passkey makes this browser's key, the
 * sync provider shows the identities that key is a member of or may join,
 * and a new identity kept on this browser asks whether to create its first
 * vault. Rust decides each identity's one setup action; this class runs it.
 */
export class FirstRunActions {
  readonly keyring: FirstRunKeyring;

  constructor(private readonly vault: VaultState) {
    this.keyring = new FirstRunKeyring(vault);
  }

  /** Only a browser without a local keyring can use the first-run creation path. */
  canCreateFromEmptyDrive(): boolean {
    const vault = this.vault;
    const directory = vault.identityDirectory;
    return (
      vault.firstRun === FirstRunStage.Off &&
      vault.keyringRecoveryOpen &&
      vault.keyringRecoveryActive &&
      !vault.identityInUse &&
      !vault.localVaultPresent &&
      vault.localVaults.length === 0 &&
      directory.kind === IdentityDirectoryLoadKind.Ready &&
      directory.view.identities.length === 0
    );
  }

  /** Protect a fresh keyring with the sign-in already staged by recovery. */
  beginEmptyDriveCreation(token: string): boolean {
    if (!this.canCreateFromEmptyDrive()) return false;
    if (!this.isDriveSignIn(token)) {
      this.vault.errorMsg = this.vault.t(I18N_KEYS.FirstRunDriveSignInChanged);
      return false;
    }
    this.vault.dismissError();
    this.vault.firstRunEmptyDriveToken = token;
    this.vault.firstRun = FirstRunStage.Protect;
    return true;
  }

  leaveProtection(): void {
    this.vault.firstRunEmptyDriveToken = "";
    this.vault.firstRun = FirstRunStage.Off;
  }

  private isDriveSignIn(token: string): boolean {
    const signIn = ProviderDraftReads.driveSignIn(this.vault.providerDraft);
    if (
      !token ||
      signIn.kind !== DraftDriveSignInKind.SignedIn ||
      signIn.access.authorization.accessToken !== token
    )
      return false;
    try {
      return googleOAuthSession.isDriveAccessCurrent(signIn.access);
    } catch {
      return false;
    }
  }

  private driveSignInChanged(): void {
    this.leaveProtection();
    this.vault.errorMsg = this.vault.t(I18N_KEYS.FirstRunDriveSignInChanged);
  }

  /** A fresh device chooses storage before committing to a keyring.
   * Repeated protection notifications must not advance setup or create a vault. */
  async createWithDeviceKeys(label: string): Promise<void> {
    const vault = this.vault;
    switch (vault.firstRun) {
      case FirstRunStage.Off:
      case FirstRunStage.Connect:
        await vault.createLocalVaultWithDeviceKeys(label);
        return;
      case FirstRunStage.Discover:
      case FirstRunStage.LocalVault:
      case FirstRunStage.Storage:
      case FirstRunStage.Sync:
      case FirstRunStage.Name:
      case FirstRunStage.Vault:
      case FirstRunStage.Joining:
        return;
      case FirstRunStage.Protect:
        break;
    }
    const driveToken = vault.firstRunEmptyDriveToken;
    if (driveToken && !this.isDriveSignIn(driveToken)) {
      this.driveSignInChanged();
      return;
    }
    const initialized = await vault.initDeviceIdentity();
    if (
      vault.firstRun !== FirstRunStage.Protect ||
      vault.firstRunEmptyDriveToken !== driveToken
    )
      return;
    if (initialized.isErr()) {
      this.leaveProtection();
      vault.errorMsg = vault.t(initialized.error.translationKey);
      return;
    }
    if (driveToken) {
      if (!this.isDriveSignIn(driveToken)) {
        this.driveSignInChanged();
        return;
      }
      vault.cancelKeyringRecovery();
      vault.keyringRecoveryOpen = false;
      vault.firstRunSyncSource = FirstRunSyncSource.GoogleDrive;
      this.nameNew(FirstRunPlace.SyncProvider);
      return;
    }
    // Keep the protected device key free to adopt an existing cloud keyring.
    vault.firstRun = FirstRunStage.Storage;
  }

  /** Only an explicit creation commits the public keyring name. */
  private async createFreshVault(label: string): Promise<boolean> {
    const vault = this.vault;
    const stage = vault.firstRun;
    const epoch = vault.sessionEpoch;
    if (
      !label.trim() ||
      !vault.deviceProtectionReady ||
      vault.isVerifying ||
      vault.isAuthenticated
    )
      return false;
    vault.isVerifying = true;
    try {
      const named = await this.nameIdentity(
        vault.t(I18N_KEYS.FirstRunNamePlaceholder),
      );
      if (
        vault.firstRun !== stage ||
        vault.sessionEpoch !== epoch ||
        !this.keyring.current() ||
        !vault.deviceProtectionReady
      )
        return false;
      if (named.isErr()) {
        vault.errorMsg = vault.t(named.error.translationKey);
        return false;
      }
    } finally {
      vault.isVerifying = false;
    }
    await vault.createLocalVaultWithDeviceKeys(label.trim());
    return vault.isAuthenticated && vault.firstRun === stage;
  }

  /** Local creation temporarily switches the draft to this browser. Restore
   * the chosen provider, including its bound target, for the pending sync. */
  async createCloudVault(label: string): Promise<boolean> {
    const vault = this.vault;
    if (vault.firstRun !== FirstRunStage.Discover) return false;
    const setup = vault.loginSetup;
    if (setup.kind !== LoginSetupKind.Active) return false;
    const adding = vault.addProviderOpen;
    const draft = vault.providerDraft;
    if (
      !label.trim() ||
      !(await this.keyring.prepare()) ||
      !this.keyring.current()
    )
      return false;
    const device = vault.deviceId;
    const location = window.location.href;
    const epoch = vault.sessionEpoch;
    const created = await this.createFreshVault(label);
    if (
      vault.firstRun !== FirstRunStage.Discover ||
      !vault.deviceProtectionReady ||
      vault.deviceId !== device ||
      window.location.href !== location ||
      (!created && vault.sessionEpoch !== epoch) ||
      (vault.providerDraft !== draft && vault.providerDraft.type !== "local")
    )
      return false;
    vault.activateLoginSetup(setup.providerKind);
    vault.addProviderOpen = adding;
    vault.stageProviderDraft(draft);
    return created;
  }

  /** Stage Google Drive, ready for its sign-in. */
  beginGoogleDrive(): void {
    this.vault.beginProviderSetup(ProviderSetupKinds.GOOGLE_DRIVE);
    this.vault.firstRunSyncSource = FirstRunSyncSource.GoogleDrive;
  }

  /** Stage S3 in place of Google Drive; its form supplies the connection. */
  beginS3(): void {
    this.vault.beginProviderSetup(ProviderSetupKinds.S3);
    this.vault.firstRunSyncSource = FirstRunSyncSource.S3;
  }

  /** Stage Google Drive when the step opens, unless the draft already is
   * the picked source's: Back keeps a staged S3 location or Drive sign-in. */
  stageOnEntry(): void {
    switch (this.vault.providerDraft.type) {
      case "s3":
      case "oauth-file":
        return;
      case "local":
      case "local-folder":
      case "github":
        this.beginGoogleDrive();
    }
  }

  /** The listed S3 location the connection reads from, if it is one. */
  static s3Location(connection: FirstRunConnection): FirstRunS3Location {
    switch (connection.kind) {
      case FirstRunConnectionKind.NotConnected:
        return { kind: FirstRunS3LocationKind.Absent };
      case FirstRunConnectionKind.Connected:
        return FirstRunActions.listedS3(connection.source);
    }
  }

  private static listedS3(source: FirstRunProviderSource): FirstRunS3Location {
    switch (source.kind) {
      case "s3":
        return {
          kind: FirstRunS3LocationKind.Shown,
          configuration: source.configuration,
        };
      case "googleDrive":
        return { kind: FirstRunS3LocationKind.Absent };
    }
  }

  /** The source the picked provider lists from, read from the draft. */
  connection(): FirstRunConnection {
    const draft = this.vault.providerDraft;
    switch (this.syncSource()) {
      case FirstRunSyncSource.GoogleDrive:
        return FirstRunActions.driveConnection(draft);
      case FirstRunSyncSource.S3:
        return FirstRunActions.s3Connection(draft);
    }
  }

  static driveConnection(draft: ProviderDraft): FirstRunConnection {
    const signIn = ProviderDraftReads.driveSignIn(draft);
    switch (signIn.kind) {
      case DraftDriveSignInKind.SignedIn:
        return {
          kind: FirstRunConnectionKind.Connected,
          source: {
            kind: "googleDrive",
            accessToken: signIn.access.authorization.accessToken,
          },
        };
      case DraftDriveSignInKind.NotSignedIn:
        return { kind: FirstRunConnectionKind.NotConnected };
    }
  }

  private static s3Connection(draft: ProviderDraft): FirstRunConnection {
    const s3 = S3DraftReads.connection(draft);
    switch (s3.kind) {
      case DraftS3ConnectionKind.Ready:
        return {
          kind: FirstRunConnectionKind.Connected,
          source: { kind: "s3", configuration: s3.connection },
        };
      case DraftS3ConnectionKind.NotReady:
        return { kind: FirstRunConnectionKind.NotConnected };
    }
  }

  /** The provider picked last: S3 once its row was picked, Google Drive
   * otherwise. It stays picked after the save, so a retried connect runs
   * on the same provider. */
  syncSource(): FirstRunSyncSource {
    return this.vault.firstRunSyncSource;
  }

  /** The keyrings a sync provider holds, read without saving or connecting
   * it. Google Drive reads with the staged sign-in the source's token comes
   * from. An S3 key the server refuses says so; Rust reads the refusal. */
  async listVaults(source: FirstRunProviderSource): Promise<FirstRunVaultRead> {
    const vault = this.vault;
    switch (source.kind) {
      case "googleDrive": {
        const listed = await new VaultOAuthActions(
          vault,
        ).listGoogleDriveVaults();
        if (listed.isErr()) {
          const report = listed.error.report(
            I18N_KEYS.ProviderSetupGoogleVaultsListFailed,
          );
          const warning: ProviderInventoryWarning = {
            provider: source.kind,
            action: ProviderInventoryAction.List,
            report,
          };
          ProviderInventoryDiagnostics.record(warning);
          return {
            kind: FirstRunInventoryKind.Failed,
            failure: report.messageKey,
          };
        }
        return {
          kind: FirstRunInventoryKind.Loaded,
          listing: listedVaults(listed.value),
        };
      }
      case "s3":
        try {
          const listing = await list_s3_vaults(
            source.configuration,
            vault.deviceId,
          );
          return { kind: FirstRunInventoryKind.Loaded, listing };
        } catch (cause) {
          const report = OperationFailure.caught(cause).report(
            I18N_KEYS.ProviderSetupS3ListFailed,
          );
          const warning: ProviderInventoryWarning = {
            provider: source.kind,
            action: ProviderInventoryAction.List,
            report,
          };
          ProviderInventoryDiagnostics.record(warning);
          return {
            kind: FirstRunInventoryKind.Failed,
            failure: report.messageKey,
          };
        }
    }
  }

  /** Name a new identity next: on the signed-in sync provider, or on this
   * browser only. */
  nameNew(place: FirstRunPlace): void {
    const vault = this.vault;
    if (place === FirstRunPlace.ThisBrowser) vault.cancelProviderSetup();
    vault.firstRunPlace = place;
    vault.firstRun = FirstRunStage.Name;
  }

  /** Return to the storage decision for a local name, or to a staged provider. */
  backFromKeyring(): void {
    const vault = this.vault;
    vault.firstRunEmptyDriveToken = "";
    vault.firstRunJoin = { kind: FirstRunJoinKind.None };
    vault.firstRun =
      vault.firstRun === FirstRunStage.Name &&
      vault.firstRunPlace === FirstRunPlace.ThisBrowser
        ? FirstRunStage.Storage
        : FirstRunStage.Sync;
  }

  /** Name the new identity. Kept on this browser, it then asks whether to
   * create a first vault. On the sync provider it creates that vault at
   * once: the signed-in provider stays staged, so the vault connects it next
   * without another sign-in. */
  async createNamed(name: string): Promise<void> {
    const vault = this.vault;
    const label = name.trim();
    if (!label) return;
    const driveToken = vault.firstRunEmptyDriveToken;
    if (driveToken && !this.isDriveSignIn(driveToken)) {
      this.driveSignInChanged();
      return;
    }
    const named = await this.nameIdentity(label);
    if (driveToken && vault.firstRunEmptyDriveToken !== driveToken) return;
    if (driveToken && !this.isDriveSignIn(driveToken)) {
      this.driveSignInChanged();
      return;
    }
    if (named.isErr()) {
      vault.errorMsg = vault.t(named.error.translationKey);
      return;
    }
    if (vault.firstRunPlace === FirstRunPlace.ThisBrowser) {
      vault.firstRun = FirstRunStage.Vault;
      return;
    }
    const staged: FirstRunStagedProvider = {
      source: this.syncSource(),
      draft: vault.providerDraft,
    };
    const vaultName = vault.t(I18N_KEYS.WorkspaceFirstIdentityVaultLabel);
    vault.firstRunEmptyDriveToken = "";
    // The vault is made on this browser first. A sign-in still staged would
    // be saved with it as a Google Drive provider without its Nook folder,
    // which no sync can use; it is staged again below to connect with one.
    vault.cancelProviderSetup();
    await vault.createLocalVaultWithDeviceKeys(vaultName);
    if (!vault.isAuthenticated) return;
    if (
      vault.firstRunPlace === FirstRunPlace.SyncProvider &&
      this.restage(staged) === FirstRunRestage.Staged
    ) {
      vault.firstRun = FirstRunStage.Connect;
      return;
    }
    vault.firstRun = FirstRunStage.Off;
  }

  /** Stage the provider the identity was named on again, so the Connect
   * step connects it without another sign-in or form. */
  private restage(staged: FirstRunStagedProvider): FirstRunRestage {
    switch (provider_draft_credential_readiness(staged.draft).state) {
      case "required":
        return FirstRunRestage.NothingStaged;
      case "ready":
        break;
    }
    switch (staged.source) {
      case FirstRunSyncSource.GoogleDrive:
        this.beginGoogleDrive();
        break;
      case FirstRunSyncSource.S3:
        this.beginS3();
        break;
    }
    this.vault.stageProviderDraft(staged.draft);
    return FirstRunRestage.Staged;
  }

  /** The identity kept on this browser gets its first vault, named here. */
  async createFirstVault(name: string): Promise<void> {
    const vault = this.vault;
    const label = name.trim();
    if (!label) return;
    const localOnly = vault.firstRun === FirstRunStage.LocalVault;
    if (localOnly) {
      if (!(await this.keyring.prepare()) || !this.keyring.current()) return;
      if (!(await this.createFreshVault(label))) return;
    } else {
      await vault.createLocalVaultWithDeviceKeys(label);
      if (!vault.isAuthenticated) return;
    }
    vault.firstRun = FirstRunStage.Off;
    // Show the keyring checklist after local-only setup. Preserve other
    // destinations, including the extension's pending consent request.
    const current = new WorkspacePath(window.location.pathname).route;
    if (
      current.kind === WorkspaceRouteLookupKind.Workspace &&
      (current.route === WorkspaceRoute.Vault ||
        current.route === WorkspaceRoute.Setup)
    ) {
      vault.openSection(
        localOnly ? WorkspaceSection.Identities : WorkspaceSection.Setup,
      );
    }
  }

  /** Run the action picked for one listed identity. */
  async runOn(run: FirstRunIdentityRun): Promise<void> {
    switch (run.action) {
      case FirstRunIdentityAction.Continue:
        return this.continueOn(run);
      case FirstRunIdentityAction.AskToJoin:
        return this.askToJoin(run);
      case FirstRunIdentityAction.CheckJoin:
        return this.resumeJoin(run);
    }
  }

  /** Continue on an identity this browser's key is a member of: bring it
   * here, then connect the sync provider and sync its events. */
  async continueOn({ choice, source }: FirstRunIdentity): Promise<void> {
    const vault = this.vault;
    if (choice.setup.kind !== "continue") return;
    const run: IdentityPlanRun = {
      source,
      planned: [{ choice, decision: choice.setup.decision }],
    };
    const ran = await new IdentityPlanActions(localIdentityAction(vault)).run(
      run,
    );
    if (ran.isErr()) {
      vault.errorMsg = ran.error.message(vault);
      return;
    }
    await this.connectProvider();
  }

  /** Ask to join an identity this browser's key is not a member of. The
   * key is fresh, so it asks at once; setup then waits for an answer. */
  async askToJoin(identity: FirstRunIdentity): Promise<void> {
    const vault = this.vault;
    const join = this.intent(identity);
    const asked = await new IdentityJoinActions(localIdentityAction(vault)).ask(
      join,
    );
    if (asked.isErr()) {
      vault.errorMsg = asked.error.message(vault);
      return;
    }
    if (asked.value !== IdentityJoinAsked.Requested) {
      // Setup asks only with a fresh key; say why this one cannot.
      const failure = new IdentityPlanFailure(
        IdentityPlanFailureKind.Join,
      ).because(
        asked.value === IdentityJoinAsked.WaitsForDevice
          ? I18N_KEYS.ErrorsIdentityJoinPasskeyLocked
          : I18N_KEYS.ErrorsIdentityJoinPasskeyInUse,
      );
      vault.errorMsg = failure.message(vault);
      return;
    }
    vault.firstRunJoin = { kind: FirstRunJoinKind.Asked, join };
    vault.firstRun = FirstRunStage.Joining;
  }

  /** Join an identity with one of its recovery passphrases instead of
   * asking its devices: setup shows the passphrase step for it. */
  recover(identity: FirstRunIdentity): void {
    const vault = this.vault;
    vault.firstRunJoin = {
      kind: FirstRunJoinKind.Recovering,
      join: this.intent(identity),
    };
    vault.firstRun = FirstRunStage.Joining;
  }

  /** A join asked before this page, as after a reload: wait on it again and
   * read its answer at once. */
  async resumeJoin(identity: FirstRunIdentity): Promise<void> {
    const vault = this.vault;
    vault.firstRunJoin = {
      kind: FirstRunJoinKind.Asked,
      join: this.intent(identity),
    };
    vault.firstRun = FirstRunStage.Joining;
    await this.checkJoin();
  }

  /** Read the identity's log again. Approved finishes the join and sets the
   * identity up here; pending or denied says so and changes nothing. */
  async checkJoin(): Promise<void> {
    const vault = this.vault;
    const waiting = vault.firstRunJoin;
    if (waiting.kind !== FirstRunJoinKind.Asked) return;
    const finished = await new IdentityJoinActions(
      localIdentityAction(vault),
    ).finish(waiting.join);
    if (finished.isErr()) {
      vault.errorMsg = finished.error.message(vault);
      return;
    }
    vault.firstRunJoin = { kind: FirstRunJoinKind.None };
    await this.connectProvider();
  }

  /** The identity just brought here keeps the provider: bind its Nook
   * folder, save it, and copy the identity's log there. Then a vault the
   * identity granted this browser opens through it, as after an invite:
   * each vault is its own folder under the Nook folder, so it opens by its
   * id. Setup then ends on the identities page, not inside the vault: the
   * identity's card, with the vault's panel beside it, shows what there is
   * to do next (its pages, Import, the identity's own management). A step
   * that fails keeps setup where it is, with its error. */
  async connectProvider(): Promise<boolean> {
    switch (this.syncSource()) {
      case FirstRunSyncSource.GoogleDrive:
        return this.connectProviderWith(ProviderFolderBinding.DriveFolder);
      case FirstRunSyncSource.S3:
        return this.connectProviderWith(ProviderFolderBinding.Named);
    }
  }

  /** Connect the provider a keyring was just brought here through during
   * setup. The binding says whether its folder is opened first. */
  async connectProviderWith(binding: ProviderFolderBinding): Promise<boolean> {
    const vault = this.vault;
    if (!(await this.keepProvider(binding))) return false;
    const away = vault.identityControl.grantedVaultElsewhere();
    if (away !== false) {
      const opened = await vault.identityControl.openVault(away.storeId);
      if (opened.isErr()) {
        vault.errorMsg = vault.t(opened.error.translationKey);
        return false;
      }
    }
    vault.firstRun = FirstRunStage.Off;
    vault.openSection(WorkspaceSection.Identities);
    if (away !== false) vault.vaultPanelStoreId = away.storeId;
    return true;
  }

  /** The recovery screen's end: a keyring recovered or joined there keeps
   * the provider it came through, and the page lands on the keyrings page
   * with that keyring. Its vaults come with it and open from its card, as
   * vaults kept elsewhere do; none opens on its own. A keyring a passkey
   * recovered is unlocked with that passkey first, as its card's Unlock
   * does, since its provider is saved sealed to its key. */
  async connectRecoveredKeyring(
    destination: ProviderFolderBinding | RecoveredBackup,
  ): Promise<boolean> {
    const vault = this.vault;
    const backup = typeof destination === "object" ? destination : false;
    const binding =
      typeof destination === "object" ? destination.binding : destination;
    const epoch = vault.sessionEpoch;
    const current = () =>
      !backup || (backup.current() && vault.sessionEpoch === epoch);
    if (!current()) return false;
    if (!vault.deviceProtectionReady) {
      const identityOnly: Parameters<
        DeviceProtectionActions["unlockDeviceProtection"]
      >[0] = { initializeSession: false };
      await new DeviceProtectionActions(vault).unlockDeviceProtection(
        identityOnly,
      );
      if (!vault.deviceProtectionReady) return false;
    }
    if (!current()) return false;
    if (backup) {
      const checked = await vault.identityControl.loadSnapshot(
        backup.identityId,
      );
      if (!current()) return false;
      if (
        checked.isErr() ||
        !vault.identityControl.snapshot ||
        vault.identityControl.snapshot.identityId !== backup.identityId ||
        vault.identityControl.snapshot.standing !== "member"
      ) {
        vault.errorMsg = vault.t(I18N_KEYS.ExistingBackupUnconfirmed);
        return false;
      }
    }
    const selected = () => {
      const signed = vault.identityControl.snapshot;
      return (
        current() &&
        (!backup ||
          (vault.deviceProtectionReady &&
            signed &&
            signed.identityId === backup.identityId &&
            signed.standing === "member"))
      );
    };
    const selection: ProviderFolderBinding | RecoveredBackup = backup
      ? { ...backup, current: selected }
      : binding;
    const retained = await this.keepProvider(selection);
    if (!retained || !selected()) return false;
    await new IdentityDirectoryLoader(vault).reload();
    if (!selected()) return false;
    if (backup) {
      vault.receivedVaultAccess = {
        source: ReceiverAccessSource.Backup,
        identityId: backup.identityId,
        cloud: backup.cloud,
      };
    }
    vault.keyringRecoveryOpen = false;
    new IdentityPages(vault).show(WorkspaceSection.Identities);
    return true;
  }

  /** Bind the provider's folder, save it for the keyring, and copy the
   * keyring's log there. A step that fails says why. */
  private async keepProvider(
    destination: ProviderFolderBinding | RecoveredBackup,
  ): Promise<boolean> {
    const vault = this.vault;
    vault.errorMsg = "";
    const selection = typeof destination === "object" ? destination : false;
    const current = selection ? selection.current : () => true;
    const bound = await this.bindProvider(destination);
    if (!current()) return false;
    if (bound.isErr()) {
      vault.errorMsg = vault.t(bound.error.translationKey);
      return false;
    }
    const guardedSave = new ProviderPersistenceActions(vault);
    const save: NonNullable<
      Parameters<typeof guardedSave.ensureProviderSaved>[0]
    > = { draft: vault.providerDraft, existing: false, current };
    const saved = selection
      ? await guardedSave.ensureProviderSaved(save)
      : await vault.ensureProviderSaved();
    if (!current()) return false;
    if (saved.isErr()) {
      vault.errorMsg = vault.t(saved.error.translationKey);
      return false;
    }
    const mounted = await vault.identityControl.syncWithMounts(
      selection ? selection.identityId : false,
    );
    if (!current()) return false;
    if (mounted.isErr()) {
      vault.errorMsg = vault.t(mounted.error.translationKey);
      return false;
    }
    return true;
  }

  /** Google Drive opens or creates its Nook folder before the provider is
   * saved; an S3 location names everything already. */
  private async bindProvider(
    destination: ProviderFolderBinding | RecoveredBackup,
  ): Promise<Result<FirstRunProviderBinding, OAuthFailure>> {
    const binding =
      typeof destination === "object" ? destination.binding : destination;
    switch (binding) {
      case ProviderFolderBinding.DriveFolder: {
        const folder = await new VaultOAuthActions(
          this.vault,
        ).connectGoogleVaultFolder(
          typeof destination === "object" ? destination.current : () => true,
        );
        return folder.map(() => FirstRunProviderBinding.FolderBound);
      }
      case ProviderFolderBinding.Named:
        return ok(FirstRunProviderBinding.NothingToBind);
    }
  }

  private intent({ choice, source }: FirstRunIdentity): IdentityJoinIntent {
    return {
      source,
      identityId: choice.identity.identityId,
      label: new IdentityDecisionText(this.vault).name(choice),
    };
  }

  /** Sign the explicitly chosen name for this browser's fresh keyring. */
  async nameIdentity(
    label: string,
  ): Promise<Result<FirstRunNamingOutcome, FirstRunNamingFailure>> {
    const vault = this.vault;
    const driveToken = vault.firstRunEmptyDriveToken;
    const ran = await vault.enqueueStorage<
      FirstRunNamingOutcome,
      FirstRunNamingFailure
    >(async () => {
      if (
        driveToken &&
        (vault.firstRunEmptyDriveToken !== driveToken ||
          !this.isDriveSignIn(driveToken))
      )
        return err(new FirstRunNamingFailure());
      const admitted = vault.admitManager();
      if (admitted.isErr()) return err(new FirstRunNamingFailure());
      try {
        await admitted.value.name_fresh_identity(label);
        return ok(FirstRunNamingOutcome.Named);
      } catch {
        return err(new FirstRunNamingFailure());
      }
    });
    return ran.mapErr(() => new FirstRunNamingFailure());
  }
}
