/**
 * The unified workspace: identities are the hub, a vault is opened from an
 * identity, and management pages are grouped by what they act on — the
 * identity (keys, vaults, devices, sync providers, browser settings) or the
 * open vault (imports).
 */

import { UnlockReturn } from "$lib/app/unlock-return";
import {
  ProviderAddReturns,
  type ProviderAddReturn,
} from "$lib/vault/provider-add-return";
import {
  IdentityDirectoryLoadKind,
  type IdentityDirectoryLoadState,
} from "$lib/components/devices-access/identity-directory-view";
import {
  FirstRunJoinKind,
  IdentityJoinWaitKind,
  KeyringRecoveryKind,
  type FirstRunJoin,
  type IdentityJoinWait,
  type KeyringRecovery,
} from "$lib/vault/identity-join-wait";
import {
  S3KeyFormRequests,
  type S3KeyFormRequest,
} from "$lib/vault/s3-key-form-request";
import {
  InviteKeyRequests,
  type InviteKeyRequest,
} from "$lib/vault/invite-join-keys";

export enum WorkspaceSection {
  Vault = "vault",
  Setup = "setup",
  Identities = "identities",
  /** The identity's page: what it has (devices, vaults, copies, sign-in). */
  Overview = "overview",
  Keys = "keys",
  Vaults = "vaults",
  Settings = "settings",
  Devices = "devices",
  /** Invite another phone or computer into the identity, then approve it. */
  AddDevice = "add-device",
  Sync = "sync",
  Import = "import",
}

export enum ManageSectionScope {
  Identity = "identity",
  Vault = "vault",
  None = "none",
}

/** Which management group a workspace section belongs to. */
export class WorkspaceSectionScope {
  constructor(private readonly section: WorkspaceSection) {}

  get scope(): ManageSectionScope {
    switch (this.section) {
      case WorkspaceSection.Keys:
      case WorkspaceSection.Vaults:
      case WorkspaceSection.Devices:
      case WorkspaceSection.Sync:
      case WorkspaceSection.Settings:
        return ManageSectionScope.Identity;
      case WorkspaceSection.Import:
        return ManageSectionScope.Vault;
      // The overview opens on the hub beside the identity's card; adding a
      // device is a focused flow of its own. Neither is a management page.
      case WorkspaceSection.Vault:
      case WorkspaceSection.Setup:
      case WorkspaceSection.Identities:
      case WorkspaceSection.Overview:
      case WorkspaceSection.AddDevice:
        return ManageSectionScope.None;
    }
  }
}

/** Where first-run setup stands. The identity is settled before any vault:
 * the passkey makes this browser's key, the sync provider shows the
 * identities that key belongs to or may join, and only a new identity gets
 * a first vault. */
export enum FirstRunStage {
  /** No first-run setup in progress. */
  Off = "off",
  /** The identity waits for this browser's passkey or PIN. */
  Protect = "protect",
  /** Choose this device or optional sync after device protection. */
  Storage = "storage",
  /** A protected but uncommitted browser checks a cloud for keyrings. */
  Discover = "discover",
  /** Local-only was explicitly chosen, but no keyring or vault exists yet. */
  LocalVault = "local-vault",
  /** The user chose sync: connect storage and choose a keyring there. */
  Sync = "sync",
  /** A new identity is being named, on the sync provider or this browser. */
  Name = "name",
  /** The new identity exists on this browser: create its first vault, or
   * leave it without one for now. */
  Vault = "vault",
  /** This browser asked to join an identity; one of its devices answers. */
  Joining = "joining",
  /** The new identity's first vault exists; it connects the sync provider
   * signed in to during setup. */
  Connect = "connect",
}

/** Whether a fresh device's local setup still offers the browser extension
 * before storage is chosen. */
export enum FirstRunExtensionStage {
  /** Offer the extension next. */
  Offered = "offered",
  /** Installed, skipped or continued past: choose storage next. */
  Passed = "passed",
}

/** Whether joining with an invite waits for an iCloud sign-in. */
export enum JoinICloudSignIn {
  /** No invite asked for iCloud. */
  NotNeeded = "not-needed",
  /** The invite is kept in iCloud and this browser is not signed in yet. */
  Needed = "needed",
}

/** Where a new identity created during setup is kept. */
export enum FirstRunPlace {
  ThisBrowser = "this-browser",
  SyncProvider = "sync-provider",
}

/** The sync provider first run lists keyrings from and connects. */
export enum FirstRunSyncSource {
  GoogleDrive = "google-drive",
  S3 = "s3",
}

/** Where creating another identity stands. */
export enum NewIdentityStage {
  /** No identity being created. */
  Off = "off",
  /** The new identity is being named. */
  Name = "name",
  /** The new identity waits for its own passkey. */
  Key = "key",
  /** The identity exists; offer its first vault. */
  Ready = "ready",
}

export class VaultUiState {
  workspaceSection = $state<WorkspaceSection>(WorkspaceSection.Vault);
  /** Survives panel cancellation and navigation until the identity authenticates. */
  identityTransitionPending = $state(false);
  helpOpen = $state(false);
  /** The access check page is open, unlocked or not. */
  accessCheckOpen = $state(false);
  firstRun = $state<FirstRunStage>(FirstRunStage.Off);
  firstRunExtension = $state<FirstRunExtensionStage>(
    FirstRunExtensionStage.Offered,
  );
  /** Sign-in that the recovery picker verified before starting protection. */
  firstRunEmptyDriveToken = $state("");
  /** An invite kept in iCloud asked this browser to sign in to iCloud. */
  joinICloudSignIn = $state<JoinICloudSignIn>(JoinICloudSignIn.NotNeeded);
  /** The providers of an invite whose keys this device adds, once the join
   * screen asks for them. */
  inviteKeyRequest = $state.raw<InviteKeyRequest>(InviteKeyRequests.NONE);
  /** The Sync page opens this S3 provider's Add key form. */
  s3KeyFormRequest = $state.raw<S3KeyFormRequest>(S3KeyFormRequests.CLOSED);
  /** The page of an identity unlocked without an open vault: its overview
   * beside its card, or one of its pages; Identities is the hub alone. */
  identityPage = $state<WorkspaceSection>(WorkspaceSection.Identities);
  /** An unlocked keyring can invite a device from either its card or overview. */
  deviceInviteOrigin = $state<
    WorkspaceSection.Identities | WorkspaceSection.Overview
  >(WorkspaceSection.Overview);
  /** Where adding a sync provider returns once it adds one. */
  providerAddReturn = $state.raw<ProviderAddReturn>(ProviderAddReturns.STAY);
  /** Where a new identity created during setup is kept. */
  firstRunPlace = $state<FirstRunPlace>(FirstRunPlace.ThisBrowser);
  /** The sync provider picked during setup. Saving it projects the saved
   * credentials back, so it is kept here, not read from the storage mode. */
  firstRunSyncSource = $state<FirstRunSyncSource>(
    FirstRunSyncSource.GoogleDrive,
  );
  /** The identity this browser asked to join during setup. */
  firstRunJoin = $state.raw<FirstRunJoin>({ kind: FirstRunJoinKind.None });
  newIdentity = $state<NewIdentityStage>(NewIdentityStage.Off);
  /** The name given to the identity being created. */
  newIdentityName = $state("");
  /** The vault opened beside its identity card. It stays open while the
   * vault unlocks, so unlocking does not go into the vault by itself. */
  vaultPanelStoreId = $state("");
  /** The deep link a panel unlock interrupted, for Open vault to return to. */
  readonly unlockReturn = new UnlockReturn();
  /** Recovering a keyring from a sync provider (Recover keyring). The
   * unlocked workspace sets it before locking, so the locked identities
   * page continues the recovery beside the cards. */
  keyringRecoveryOpen = $state(false);
  /** The identity directory as last read, shared by every identities hub:
   * the workspace that replaces the login screen as a vault opens shows the
   * same cards at once and reads them again behind them. */
  identityDirectory = $state<IdentityDirectoryLoadState>({
    kind: IdentityDirectoryLoadKind.Loading,
  });
  /** A join to an identity that waits for the fresh key it asks with: the
   * device protection gate, or a new local identity's key ceremony. */
  identityJoin = $state<IdentityJoinWait>({ kind: IdentityJoinWaitKind.Idle });
  /** A keyring listed on a sync provider that this browser joins with one
   * of its recovery passphrases: its words are typed next. */
  keyringRecovery = $state.raw<KeyringRecovery>({
    kind: KeyringRecoveryKind.None,
  });
}
