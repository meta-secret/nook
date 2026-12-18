import {
  FirstRunInventoryKind,
  FirstRunInventoryReader,
  ProviderInventoryAction,
  ProviderInventoryDiagnostics,
  type FirstRunProviderSource,
  type FirstRunVaultRead,
  type ProviderInventoryWarning,
} from "./first-run-inventory";
import { FirstRunKeyring } from "./first-run-keyring.svelte";
import { err, ok, type Result } from "neverthrow";
import {
  provider_draft_credential_readiness,
  type NookProviderSource,
  type S3Connection,
  type ProviderDraft,
  type ProviderKeyringChoice,
} from "$app-wasm";
import {
  WorkspacePath,
  WorkspaceRoute,
  WorkspaceRouteLookupKind,
} from "$lib/app/workspace-route";
import type { OAuthFailure } from "$lib/auth/oauth-failure";
import { googleOAuthSession } from "$lib/auth/google/oauth";
import { KeyringDecisionText } from "$lib/components/provider-vaults/keyring-plan.svelte";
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
  type KeyringJoinIntent,
} from "$lib/vault/keyring-join-wait";
import {
  localKeyringAction,
  KeyringJoinActions,
  KeyringJoinAsked,
  KeyringPlanActions,
  KeyringPlanFailure,
  KeyringPlanFailureKind,
  type KeyringPlanRun,
} from "$lib/vault/keyring-plan-actions";
import { VaultOAuthActions } from "$lib/vault/oauth";
import { DeviceProtectionActions } from "$lib/vault/device-protection.svelte";
import {
  ActiveVaultKind,
  LoginSetupKind,
} from "$lib/vault/state/provider.svelte";
import { ReceiverAccessSource } from "$lib/vault/state/session.svelte";
import type { ProviderKind } from "$lib/auth/providers";
import { ProviderPersistenceActions } from "$lib/vault/provider-persistence.svelte";
import { KeyringPages } from "$lib/vault/keyring-pages";
import { KeyringDirectoryLoader } from "$lib/components/keyrings/keyring-directory-loader.svelte";
import { KeyringDirectoryLoadKind } from "$lib/components/devices-access/keyring-directory-view";
import {
  FirstRunStage,
  FirstRunSyncSource,
  WorkspaceSection,
} from "$lib/vault/state/ui.svelte";
import { I18N_KEYS } from "../../../generated/i18n-keys";

export {
  FirstRunInventoryKind,
  ProviderInventoryAction,
  ProviderInventoryDiagnostics,
  type FirstRunProviderSource,
  type FirstRunVaultRead,
  type FirstRunInventory,
} from "./first-run-inventory";

export type BackupSelection = {
  readonly keyringId: string;
  readonly current: () => boolean;
};
export type BackupRestore = (selection: BackupSelection) => Promise<boolean>;

export type RecoveredBackup = {
  readonly binding: ProviderFolderBinding;
  readonly cloud: ProviderKind;
  readonly keyringId: string;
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

/** One keyring a sync provider holds, and the provider it was read from. */
export type FirstRunKeyringChoice = {
  readonly choice: ProviderKeyringChoice;
  readonly source: NookProviderSource;
};

/** The one action setup offers for a keyring. */
export enum FirstRunKeyringAction {
  /** This browser's key is a member: bring the keyring here and sync. */
  Continue = "continue",
  /** Not a member: ask its devices to let this browser in. */
  AskToJoin = "ask-to-join",
  /** A join was asked before: read its answer. */
  CheckJoin = "check-join",
}

/** An action picked for one listed keyring. */
export type FirstRunKeyringRun = FirstRunKeyringChoice & {
  readonly action: FirstRunKeyringAction;
};

/** The fresh keyring took its name. */
enum FirstRunNamingOutcome {
  Named = "named",
}

/** The keyring could not be named. */
class FirstRunNamingFailure {
  readonly translationKey = I18N_KEYS.FirstRunNameFailed;
}

/** The provider the new keyring was named on, staged before its vault
 * was made on this browser. */
type FirstRunStagedProvider = {
  readonly source: FirstRunSyncSource;
  readonly draft: ProviderDraft;
};

/** Whether the named keyring's provider is staged again to connect. */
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
 * First-run setup, keyring first: the passkey makes this browser's key, the
 * sync provider shows the keyrings that key is a member of or may join,
 * and a new keyring kept on this browser asks whether to create its first
 * vault. Rust decides each keyring's one setup action; this class runs it.
 */
export class FirstRunActions {
  readonly keyring: FirstRunKeyring;

  constructor(private readonly vault: VaultState) {
    this.keyring = new FirstRunKeyring(vault);
  }

  /** Only a browser without a local keyring can use the first-run creation path. */
  canCreateFromEmptyDrive(): boolean {
    const vault = this.vault;
    const directory = vault.keyringDirectory;
    return (
      vault.firstRun === FirstRunStage.Off &&
      vault.keyringRecoveryOpen &&
      vault.keyringRecoveryActive &&
      !vault.keyringInUse &&
      !vault.localVaultPresent &&
      vault.localVaults.length === 0 &&
      directory.kind === KeyringDirectoryLoadKind.Ready &&
      directory.view.keyrings.length === 0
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
      case FirstRunStage.Welcome:
      case FirstRunStage.Discover:
      case FirstRunStage.LocalVault:
      case FirstRunStage.Storage:
      case FirstRunStage.Sync:
      case FirstRunStage.Name:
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
      this.nameNew();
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
      const named = await this.nameKeyring(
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
    const read = await new FirstRunInventoryReader(this.vault).read(source);
    return read.match<FirstRunVaultRead>(
      (listing) => ({ kind: FirstRunInventoryKind.Loaded, listing }),
      (report) => {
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
      },
    );
  }

  /** Name a new keyring on the signed-in sync provider next. */
  nameNew(): void {
    this.vault.firstRun = FirstRunStage.Name;
  }

  /** Return to the staged sync provider's keyrings. */
  backFromKeyring(): void {
    const vault = this.vault;
    vault.firstRunEmptyDriveToken = "";
    vault.firstRunJoin = { kind: FirstRunJoinKind.None };
    vault.firstRun = FirstRunStage.Sync;
  }

  /** Name the new keyring on the sync provider and create its first vault at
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
    const named = await this.nameKeyring(label);
    if (driveToken && vault.firstRunEmptyDriveToken !== driveToken) return;
    if (driveToken && !this.isDriveSignIn(driveToken)) {
      this.driveSignInChanged();
      return;
    }
    if (named.isErr()) {
      vault.errorMsg = vault.t(named.error.translationKey);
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
    if (this.restage(staged) === FirstRunRestage.Staged) {
      vault.firstRun = FirstRunStage.Connect;
      return;
    }
    vault.firstRun = FirstRunStage.Off;
  }

  /** Stage the provider the keyring was named on again, so the Connect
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

  /** Keep it on this device: name a keyring on this browser and create its
   * first vault at once, with the default vault name. Setup then ends on the
   * keyrings page with the new vault's panel beside its card, as a cloud
   * setup does: its actions lead, and the vault can be renamed there. */
  async createLocalVault(): Promise<void> {
    const vault = this.vault;
    switch (vault.firstRun) {
      case FirstRunStage.Storage:
      case FirstRunStage.LocalVault:
        break;
      case FirstRunStage.Off:
      case FirstRunStage.Welcome:
      case FirstRunStage.Protect:
      case FirstRunStage.Discover:
      case FirstRunStage.Sync:
      case FirstRunStage.Name:
      case FirstRunStage.Joining:
      case FirstRunStage.Connect:
        return;
    }
    vault.firstRun = FirstRunStage.LocalVault;
    if (!(await this.keyring.prepare()) || !this.keyring.current()) return;
    const label = vault.t(I18N_KEYS.FirstRunGuidePersonalVault);
    if (!(await this.createFreshVault(label))) return;
    this.finishFirstVault(WorkspaceSection.Keyrings);
    const created = vault.activeVault;
    if (created.kind === ActiveVaultKind.Open)
      vault.vaultPanelStoreId = created.storeId;
  }

  /** A keyring already kept on this browser without a vault gets its first
   * vault, with the default vault name. */
  async createFirstVault(): Promise<void> {
    const vault = this.vault;
    await vault.createLocalVaultWithDeviceKeys(
      vault.t(I18N_KEYS.FirstRunGuidePersonalVault),
    );
    if (!vault.isAuthenticated) return;
    this.finishFirstVault(WorkspaceSection.Setup);
  }

  /** Leave setup for the first vault's page. Preserve other destinations,
   * including the extension's pending consent request. */
  private finishFirstVault(section: WorkspaceSection): void {
    const vault = this.vault;
    vault.firstRun = FirstRunStage.Off;
    const current = new WorkspacePath(window.location.pathname).route;
    if (
      current.kind === WorkspaceRouteLookupKind.Workspace &&
      (current.route === WorkspaceRoute.Vault ||
        current.route === WorkspaceRoute.Setup)
    ) {
      vault.openSection(section);
    }
  }

  /** Run the action picked for one listed keyring. */
  async runOn(run: FirstRunKeyringRun): Promise<void> {
    switch (run.action) {
      case FirstRunKeyringAction.Continue:
        return this.continueOn(run);
      case FirstRunKeyringAction.AskToJoin:
        return this.askToJoin(run);
      case FirstRunKeyringAction.CheckJoin:
        return this.resumeJoin(run);
    }
  }

  /** Continue on a keyring this browser's key is a member of: bring it
   * here, then connect the sync provider and sync its events. */
  async continueOn({ choice, source }: FirstRunKeyringChoice): Promise<void> {
    const vault = this.vault;
    if (choice.setup.kind !== "continue") return;
    const run: KeyringPlanRun = {
      source,
      planned: [{ choice, decision: choice.setup.decision }],
    };
    const ran = await new KeyringPlanActions(localKeyringAction(vault)).run(
      run,
    );
    if (ran.isErr()) {
      vault.errorMsg = ran.error.message(vault);
      return;
    }
    await this.connectProvider();
  }

  /** Ask to join a keyring this browser's key is not a member of. The
   * key is fresh, so it asks at once; setup then waits for an answer. */
  async askToJoin(keyring: FirstRunKeyringChoice): Promise<void> {
    const vault = this.vault;
    const join = this.intent(keyring);
    const asked = await new KeyringJoinActions(localKeyringAction(vault)).ask(
      join,
    );
    if (asked.isErr()) {
      vault.errorMsg = asked.error.message(vault);
      return;
    }
    if (asked.value !== KeyringJoinAsked.Requested) {
      // Setup asks only with a fresh key; say why this one cannot.
      const failure = new KeyringPlanFailure(
        KeyringPlanFailureKind.Join,
      ).because(
        asked.value === KeyringJoinAsked.WaitsForDevice
          ? I18N_KEYS.ErrorsIdentityJoinPasskeyLocked
          : I18N_KEYS.ErrorsIdentityJoinPasskeyInUse,
      );
      vault.errorMsg = failure.message(vault);
      return;
    }
    vault.firstRunJoin = { kind: FirstRunJoinKind.Asked, join };
    vault.firstRun = FirstRunStage.Joining;
  }

  /** Join a keyring with one of its recovery passphrases instead of
   * asking its devices: setup shows the passphrase step for it. */
  recover(keyring: FirstRunKeyringChoice): void {
    const vault = this.vault;
    vault.firstRunJoin = {
      kind: FirstRunJoinKind.Recovering,
      join: this.intent(keyring),
    };
    vault.firstRun = FirstRunStage.Joining;
  }

  /** A join asked before this page, as after a reload: wait on it again and
   * read its answer at once. */
  async resumeJoin(keyring: FirstRunKeyringChoice): Promise<void> {
    const vault = this.vault;
    vault.firstRunJoin = {
      kind: FirstRunJoinKind.Asked,
      join: this.intent(keyring),
    };
    vault.firstRun = FirstRunStage.Joining;
    await this.checkJoin();
  }

  /** Read the keyring's log again. Approved finishes the join and sets the
   * keyring up here; pending or denied says so and changes nothing. */
  async checkJoin(): Promise<void> {
    const vault = this.vault;
    const waiting = vault.firstRunJoin;
    if (waiting.kind !== FirstRunJoinKind.Asked) return;
    const finished = await new KeyringJoinActions(
      localKeyringAction(vault),
    ).finish(waiting.join);
    if (finished.isErr()) {
      vault.errorMsg = finished.error.message(vault);
      return;
    }
    vault.firstRunJoin = { kind: FirstRunJoinKind.None };
    await this.connectProvider();
  }

  /** The keyring just brought here keeps the provider: bind its Nook
   * folder, save it, and copy the keyring's log there. Then a vault the
   * keyring granted this browser opens through it, as after an invite:
   * each vault is its own folder under the Nook folder, so it opens by its
   * id. Setup then ends on the keyrings page, not inside the vault: the
   * keyring's card, with the vault's panel beside it, shows what there is
   * to do next (its pages, Import, the keyring's own management). A step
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
    const away = vault.keyringControl.grantedVaultElsewhere();
    if (away !== false) {
      const opened = await vault.keyringControl.openVault(away.storeId);
      if (opened.isErr()) {
        vault.errorMsg = vault.t(opened.error.translationKey);
        return false;
      }
    }
    vault.firstRun = FirstRunStage.Off;
    vault.openSection(WorkspaceSection.Keyrings);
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
      const keyringOnly: Parameters<
        DeviceProtectionActions["unlockDeviceProtection"]
      >[0] = { initializeSession: false };
      await new DeviceProtectionActions(vault).unlockDeviceProtection(
        keyringOnly,
      );
      if (!vault.deviceProtectionReady) return false;
    }
    if (!current()) return false;
    if (backup) {
      const checked = await vault.keyringControl.loadSnapshot(backup.keyringId);
      if (!current()) return false;
      if (
        checked.isErr() ||
        !vault.keyringControl.snapshot ||
        vault.keyringControl.snapshot.keyringId !== backup.keyringId ||
        vault.keyringControl.snapshot.standing !== "member"
      ) {
        vault.errorMsg = vault.t(I18N_KEYS.ExistingBackupUnconfirmed);
        return false;
      }
    }
    const selected = () => {
      const signed = vault.keyringControl.snapshot;
      return (
        current() &&
        (!backup ||
          (vault.deviceProtectionReady &&
            signed &&
            signed.keyringId === backup.keyringId &&
            signed.standing === "member"))
      );
    };
    const selection: ProviderFolderBinding | RecoveredBackup = backup
      ? { ...backup, current: selected }
      : binding;
    const retained = await this.keepProvider(selection);
    if (!retained || !selected()) return false;
    await new KeyringDirectoryLoader(vault).reload();
    if (!selected()) return false;
    if (backup) {
      vault.receivedVaultAccess = {
        source: ReceiverAccessSource.Backup,
        keyringId: backup.keyringId,
        cloud: backup.cloud,
      };
    }
    vault.keyringRecoveryOpen = false;
    new KeyringPages(vault).show(WorkspaceSection.Keyrings);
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
    const mounted = await vault.keyringControl.syncWithMounts(
      selection ? selection.keyringId : false,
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

  private intent({ choice, source }: FirstRunKeyringChoice): KeyringJoinIntent {
    return {
      source,
      keyringId: choice.keyring.keyringId,
      label: new KeyringDecisionText(this.vault).name(choice),
    };
  }

  /** Sign the explicitly chosen name for this browser's fresh keyring. */
  async nameKeyring(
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
        await admitted.value.name_fresh_keyring(label);
        return ok(FirstRunNamingOutcome.Named);
      } catch {
        return err(new FirstRunNamingFailure());
      }
    });
    return ran.mapErr(() => new FirstRunNamingFailure());
  }
}
