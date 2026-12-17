/**
 * The unified workspace: keyrings are the hub, a vault is opened from a
 * keyring, and management pages are grouped by what they act on — the
 * keyring (keys, vaults, devices, sync providers, browser settings) or the
 * open vault (imports).
 */

import { UnlockReturn } from "$lib/app/unlock-return";
import {
  ProviderAddReturns,
  type ProviderAddReturn,
} from "$lib/vault/provider-add-return";
import {
  KeyringDirectoryLoadKind,
  type KeyringDirectoryLoadState,
} from "$lib/components/devices-access/keyring-directory-view";
import {
  FirstRunJoinKind,
  KeyringJoinWaitKind,
  KeyringRecoveryKind,
  type FirstRunJoin,
  type KeyringJoinWait,
  type KeyringRecovery,
} from "$lib/vault/keyring-join-wait";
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
  Keyrings = "keyrings",
  /** The keyring's page: what it has (devices, vaults, copies, sign-in). */
  Overview = "overview",
  Keys = "keys",
  Vaults = "vaults",
  Settings = "settings",
  Devices = "devices",
  /** Invite another phone or computer into the keyring, then approve it. */
  AddDevice = "add-device",
  Sync = "sync",
  Import = "import",
}

/** Where first-run setup stands. The keyring is settled before any vault:
 * the passkey makes this browser's key, the sync provider shows the
 * keyrings that key belongs to or may join, and only a new keyring gets
 * a first vault. */
export enum FirstRunStage {
  /** No first-run setup in progress. */
  Off = "off",
  /** Explicit Back from provisional setup, distinct from a normal setup visit. */
  Welcome = "welcome",
  /** Device protection requires a passkey. */
  Protect = "protect",
  /** Choose this device or optional sync after device protection. */
  Storage = "storage",
  /** A protected but uncommitted browser checks a cloud for keyrings. */
  Discover = "discover",
  /** Local-only was explicitly chosen, but no keyring or vault exists yet. */
  LocalVault = "local-vault",
  /** The user chose sync: connect storage and choose a keyring there. */
  Sync = "sync",
  /** A new keyring is being named, on the sync provider or this browser. */
  Name = "name",
  /** The new keyring exists on this browser: create its first vault, or
   * leave it without one for now. */
  Vault = "vault",
  /** This browser asked to join a keyring; one of its devices answers. */
  Joining = "joining",
  /** The new keyring's first vault exists; it connects the sync provider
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

/** Where a new keyring created during setup is kept. */
export enum FirstRunPlace {
  ThisBrowser = "this-browser",
  SyncProvider = "sync-provider",
}

/** The sync provider first run lists keyrings from and connects. */
export enum FirstRunSyncSource {
  GoogleDrive = "google-drive",
  S3 = "s3",
}

/** Where creating another keyring stands. */
export enum NewKeyringStage {
  /** No keyring being created. */
  Off = "off",
  /** The new keyring is being named. */
  Name = "name",
  /** The new keyring waits for its own passkey. */
  Key = "key",
  /** The keyring exists; offer its first vault. */
  Ready = "ready",
}

export class VaultUiState {
  workspaceSection = $state<WorkspaceSection>(WorkspaceSection.Vault);
  /** Survives panel cancellation and navigation until the keyring authenticates. */
  keyringTransitionPending = $state(false);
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
  /** The page of a keyring unlocked without an open vault: its overview
   * beside its card, or one of its pages; Keyrings is the hub alone. */
  keyringPage = $state<WorkspaceSection>(WorkspaceSection.Keyrings);
  /** An unlocked keyring can invite a device from either its card or overview. */
  deviceInviteOrigin = $state<
    WorkspaceSection.Keyrings | WorkspaceSection.Overview
  >(WorkspaceSection.Overview);
  /** Where adding a sync provider returns once it adds one. */
  providerAddReturn = $state.raw<ProviderAddReturn>(ProviderAddReturns.STAY);
  /** Where a new keyring created during setup is kept. */
  firstRunPlace = $state<FirstRunPlace>(FirstRunPlace.ThisBrowser);
  /** The sync provider picked during setup. Saving it projects the saved
   * credentials back, so it is kept here, not read from the storage mode. */
  firstRunSyncSource = $state<FirstRunSyncSource>(
    FirstRunSyncSource.GoogleDrive,
  );
  /** The keyring this browser asked to join during setup. */
  firstRunJoin = $state.raw<FirstRunJoin>({ kind: FirstRunJoinKind.None });
  newKeyring = $state<NewKeyringStage>(NewKeyringStage.Off);
  /** The name given to the keyring being created. */
  newKeyringName = $state("");
  /** The vault opened beside its keyring card. It stays open while the
   * vault unlocks, so unlocking does not go into the vault by itself. */
  vaultPanelStoreId = $state("");
  /** The deep link a panel unlock interrupted, for Open vault to return to. */
  readonly unlockReturn = new UnlockReturn();
  /** Recovering a keyring from a sync provider (Recover keyring). The
   * unlocked workspace sets it before locking, so the locked keyrings
   * page continues the recovery beside the cards. */
  keyringRecoveryOpen = $state(false);
  /** The keyring directory as last read, shared by every keyrings hub:
   * the workspace that replaces the login screen as a vault opens shows the
   * same cards at once and reads them again behind them. */
  keyringDirectory = $state<KeyringDirectoryLoadState>({
    kind: KeyringDirectoryLoadKind.Loading,
  });
  /** A join to a keyring that waits for the fresh key it asks with: the
   * device protection gate, or a new local keyring's key ceremony. */
  keyringJoin = $state<KeyringJoinWait>({ kind: KeyringJoinWaitKind.Idle });
  /** A keyring listed on a sync provider that this browser joins with one
   * of its recovery passphrases: its words are typed next. */
  keyringRecovery = $state.raw<KeyringRecovery>({
    kind: KeyringRecoveryKind.None,
  });
}
