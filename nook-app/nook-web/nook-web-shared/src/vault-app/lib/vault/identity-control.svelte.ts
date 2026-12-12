import { err, ok, type Result } from "neverthrow";
import { SvelteMap, SvelteSet } from "svelte/reactivity";
import type { ReceivedVaultAccess } from "./state/session.svelte";
import type { OAuthFailure } from "$lib/auth/oauth-failure";
import {
  NativeVaultStorageFailure,
  VaultStorageFailure,
  VaultStorageFailureKind,
} from "$lib/runtime/storage-failure";
import {
  generate_invite_passphrase,
  NookBrowserExtensionMembership,
  type AuthProvidersSnapshot,
  type IdentityControlSnapshot,
  type NookIdentityLogSyncOutcome,
  type IdentityVaultView,
  type NookEnrollmentIssueInput,
  type NookSecretPage,
  type NookVaultManager,
  type ProviderVaultName,
  type NookRecoveryWords,
  type NookRecoveryWordsCheck,
  type RecoveryStrength,
  type StorageProvider,
} from "$app-wasm";
import {
  IdentityRunKind,
  type IdentityRun,
} from "$lib/components/provider-vaults/identity-plan.svelte";
import { unselectedVaultScope } from "$lib/auth/providers";

type GrantedVaultConnection = {
  readonly page: NookSecretPage;
  readonly current: () => boolean;
};

/** A removed vault's files are gone from one mount. */
enum MountDeletion {
  Deleted = "deleted",
}

/** Named values required by `IdentityControl.deleteAtMount`. */
type MountVaultDeletion = {
  readonly storeId: string;
  readonly provider: StorageProvider;
};
import { IdentityStandingPresentation } from "$lib/components/identity-control/identity-standing";
import { IdentityDirectoryLoader } from "$lib/components/identities/identity-directory-loader.svelte";
import { CurrentDeviceName } from "$lib/components/settings/current-device-name";
import { browserLogRuntime } from "$lib/runtime/log";
import type { VaultState } from "$lib/vault.svelte";
import { I18N_KEYS } from "../../../generated/i18n-keys";

const log = browserLogRuntime.createLogger("identity-control");

export enum IdentityControlViewKind {
  Loading = "loading",
  Unavailable = "unavailable",
  Ready = "ready",
}

export type IdentityControlView =
  | { readonly kind: IdentityControlViewKind.Loading }
  | {
      readonly kind: IdentityControlViewKind.Unavailable;
      readonly failure: VaultStorageFailure;
    }
  | {
      readonly kind: IdentityControlViewKind.Ready;
      readonly snapshot: IdentityControlSnapshot;
    };

export enum IdentityJoinKind {
  Idle = "idle",
  Joined = "joined",
}

export type IdentityJoin =
  | { readonly kind: IdentityJoinKind.Idle }
  | {
      readonly kind: IdentityJoinKind.Joined;
      readonly identityLabel: string;
    };

export enum IdentityActionOutcome {
  Completed = "completed",
}

type IdentityManagerOperation<T> = (manager: NookVaultManager) => Promise<T>;

type IdentitySelection = string | false;
export type SelectedIdentityMount = {
  readonly identityId: string;
  readonly mountId: string;
};

type ScopedIdentityOperation<T> = {
  readonly operation: IdentityManagerOperation<T>;
  readonly expectedIdentityId: IdentitySelection;
};

type IdentityManagerRequest<T> =
  IdentityManagerOperation<T> | ScopedIdentityOperation<T>;

type IdentityMountSync = {
  readonly provider: StorageProvider;
  readonly expectedIdentityId: IdentitySelection;
};

/** Named values required by `IdentityControlModel.issueInvite`. */
export type IdentityInviteIssue = {
  readonly guided?: {
    identityId: string;
    mountId: string;
    current: () => boolean;
  };
  readonly input: NookEnrollmentIssueInput;
  readonly passphrase: string;
};

export type IdentityMemberRename = {
  readonly receiver?: ReceivedVaultAccess;
  readonly appId: string;
  readonly label: string;
};

export type KeyringRename = {
  readonly identityId: string;
  readonly label: string;
};

/** Named values required by `IdentityControlModel.beginRecoveryPassphrase`. */
export type RecoveryPassphraseRequest = {
  readonly label: string;
  readonly strength: RecoveryStrength;
};

/** A recovery passphrase the keyring holds, as its list row names it. */
export type RecoveryPassphraseRemoval = {
  readonly id: string;
  readonly label: string;
};

export enum IdentityJoinDecision {
  Approve = "approve",
  Deny = "deny",
}

/** A member's answer to one device asking to join this identity. */
export type IdentityJoinAnswer = {
  readonly appId: string;
  readonly decision: IdentityJoinDecision;
};

/** Store ids of the vaults this browser holds. */
export type HeldStoreIds = ReadonlySet<string>;

/** Identity-level devices, onboarding, and sync-provider mounts. */
export class IdentityControlModel {
  view = $state<IdentityControlView>({ kind: IdentityControlViewKind.Loading });
  join = $state<IdentityJoin>({ kind: IdentityJoinKind.Idle });
  /** Remote provider rows that carry this identity's control log. */
  mounts = $state<StorageProvider[]>([]);
  private actionPending = $state(false);
  /** A recovery decision can expose its signed vaults before their provider is saved. */
  recoveryDecision = $state<IdentityRun>({ kind: IdentityRunKind.Idle });

  get busy(): boolean {
    return (
      this.actionPending ||
      this.recoveryDecision.kind === IdentityRunKind.Running
    );
  }
  /** Names of this identity's vaults this browser does not hold, read
   * once each from the provider that replicates them with the key the
   * identity granted this browser. A vault not read, or never named, shows
   * its id. */
  readonly awayVaultNames = new SvelteMap<string, ProviderVaultName>();
  private readonly namesInFlight = new SvelteSet<string>();

  constructor(private readonly vault: VaultState) {}

  get snapshot(): IdentityControlSnapshot | false {
    return this.view.kind === IdentityControlViewKind.Ready
      ? this.view.snapshot
      : false;
  }

  /**
   * Apps that can open this identity's vaults. Before the identity log is
   * projected, the open vault's roster is that same set of apps.
   */
  memberCount(vaultRosterCount: number): number {
    const snapshot = this.snapshot;
    return snapshot === false ? vaultRosterCount : snapshot.members.length;
  }

  /**
   * Devices those apps run on: the extension in this browser shares this
   * device. Before the identity log is projected, each roster app counts.
   */
  deviceCount(vaultRosterCount: number): number {
    const snapshot = this.snapshot;
    return snapshot === false ? vaultRosterCount : snapshot.deviceCount;
  }

  /** Whether a browser extension on this device has joined the identity,
   * as nook-core projects it; none has before the log is projected. */
  extensionMembership(): NookBrowserExtensionMembership {
    const snapshot = this.snapshot;
    if (snapshot === false) return NookBrowserExtensionMembership.NotJoined;
    switch (snapshot.extensionOnThisDevice) {
      case "joined":
        return NookBrowserExtensionMembership.Joined;
      case "notJoined":
        return NookBrowserExtensionMembership.NotJoined;
    }
  }

  newPassphrase(): string {
    return generate_invite_passphrase();
  }

  private providersSnapshot(): AuthProvidersSnapshot {
    return {
      providers: $state.snapshot(this.vault.providers),
      activeVaultStoreId: unselectedVaultScope(),
    };
  }

  /** Every device in the keyring shows the others its name. A browser that
   * never got one, as the one that created the keyring, takes its browser
   * and OS name, so the devices it invites do not see a raw key id. */
  private async nameUnnamedInstallation(
    manager: NookVaultManager,
  ): Promise<void> {
    const snapshot = await manager.identity_control_snapshot(
      this.providersSnapshot(),
    );
    const member = snapshot.members.find(
      (entry) => entry.isCurrentInstallation,
    );
    if (!member || member.label.trim()) return;
    const nameRequest: ConstructorParameters<typeof CurrentDeviceName>[0] = {
      t: this.vault.t,
    };
    await manager.rename_identity_member(
      member.appId,
      new CurrentDeviceName(nameRequest).text,
    );
  }

  private async withManager<T>(
    request: IdentityManagerRequest<T>,
  ): Promise<Result<T, VaultStorageFailure>> {
    const scoped: ScopedIdentityOperation<T> =
      typeof request === "function"
        ? { operation: request, expectedIdentityId: false }
        : request;
    const { operation, expectedIdentityId } = scoped;
    const vault = this.vault;
    return vault.enqueueStorage(async () => {
      const admitted = vault.admitManager();
      if (admitted.isErr()) return err(admitted.error);
      try {
        const manager = admitted.value;
        if (expectedIdentityId !== false) {
          const snapshot = await manager.identity_control_snapshot(
            this.providersSnapshot(),
          );
          if (snapshot.identityId !== expectedIdentityId) {
            throw new Error("Selected keyring changed during rename");
          }
        }
        return ok(await operation(manager));
      } catch (failure) {
        return err(new NativeVaultStorageFailure(failure));
      }
    });
  }

  private report(failure: VaultStorageFailure): void {
    this.vault.errorMsg = this.vault.t(failure.translationKey);
  }

  /** Create or confirm the identity log, then project its current state. */
  async refresh(): Promise<Result<IdentityActionOutcome, VaultStorageFailure>> {
    const ensured = await this.withManager((manager) =>
      manager.ensure_identity_control_log(),
    );
    if (ensured.isErr()) {
      this.view = {
        kind: IdentityControlViewKind.Unavailable,
        failure: ensured.error,
      };
      return err(ensured.error);
    }
    return this.loadSnapshot();
  }

  /** Another keyring is now in use: the prior one's log, with its vaults
   * and mounts, no longer describes this browser's keyring. */
  forgetIdentity(): void {
    this.vault.receivedVaultAccess = false;
    this.view = { kind: IdentityControlViewKind.Loading };
    this.mounts = [];
    this.awayVaultNames.clear();
    this.namesInFlight.clear();
  }

  /** Read the names of the identity's granted vaults this browser does not
   * hold and has not read yet. A read that fails is logged, the vault
   * keeps showing its id, and the next read of the identity tries again;
   * nothing opens, and the open vault stays. */
  async readAwayVaultNames(held: HeldStoreIds): Promise<void> {
    const snapshot = this.snapshot;
    if (snapshot === false) return;
    const unread = snapshot.vaults.filter(
      (entry) =>
        entry.grantedToCurrentInstallation &&
        !held.has(entry.storeId) &&
        !this.awayVaultNames.has(entry.storeId) &&
        !this.namesInFlight.has(entry.storeId),
    );
    if (unread.length === 0) return;
    for (const entry of unread) this.namesInFlight.add(entry.storeId);
    const providers = this.providersSnapshot();
    const names: Array<readonly [string, ProviderVaultName]> = [];
    for (const entry of unread) {
      const read = await this.withManager((manager) =>
        manager.identity_vault_name(providers, entry.storeId),
      );
      if (read.isErr()) {
        log.warn(
          `vault name not read: ${read.error.kind} (${read.error.translationKey})`,
        );
        continue;
      }
      switch (read.value.state) {
        case "read":
          names.push([entry.storeId, read.value.name]);
          break;
        // No saved provider replicates it yet: read once one does.
        case "notReplicatedHereYet":
          break;
      }
    }
    for (const entry of unread) this.namesInFlight.delete(entry.storeId);
    // Another keyring in use since: these names are not its vaults'.
    const current = this.view;
    if (
      current.kind !== IdentityControlViewKind.Ready ||
      current.snapshot.identityId !== snapshot.identityId
    )
      return;
    for (const [storeId, name] of names) this.awayVaultNames.set(storeId, name);
  }

  /** Project the identity log this app already holds, without creating one. */
  async loadSnapshot(
    expectedIdentityId: IdentitySelection = false,
  ): Promise<Result<IdentityActionOutcome, VaultStorageFailure>> {
    const providers = this.providersSnapshot();
    const request: ScopedIdentityOperation<{
      snapshot: IdentityControlSnapshot;
      mounts: StorageProvider[];
    }> = {
      expectedIdentityId,
      operation: async (manager) => {
        const snapshot = await manager.identity_control_snapshot(providers);
        const mounts = await manager.identity_replication_providers(providers);
        return { snapshot, mounts: mounts.providers };
      },
    };
    const loaded = await this.withManager(request);
    if (loaded.isErr()) {
      if (expectedIdentityId === false) {
        this.view = {
          kind: IdentityControlViewKind.Unavailable,
          failure: loaded.error,
        };
      }
      return err(loaded.error);
    }
    this.view = {
      kind: IdentityControlViewKind.Ready,
      snapshot: loaded.value.snapshot,
    };
    this.mounts = loaded.value.mounts;
    return ok(IdentityActionOutcome.Completed);
  }

  /** Record new mounts, then union the identity log with every mount. */
  async syncWithMounts(
    selection?: IdentitySelection | SelectedIdentityMount,
  ): Promise<Result<IdentityActionOutcome, VaultStorageFailure>> {
    const expectedIdentityId =
      typeof selection === "object" ? selection.identityId : selection || false;
    const mountId = typeof selection === "object" && selection.mountId;
    const providers = this.providersSnapshot();
    const request: ScopedIdentityOperation<StorageProvider[]> = {
      expectedIdentityId,
      operation: async (manager) => {
        const snapshot = await manager.identity_control_snapshot(providers);
        if (new IdentityStandingPresentation(snapshot).isMember()) {
          await manager.record_identity_provider_mounts(providers);
        }
        return (await manager.identity_replication_providers(providers))
          .providers;
      },
    };
    const mounted = await this.withManager(request);
    if (mounted.isErr()) return err(mounted.error);
    const mounts = mountId
      ? mounted.value.filter((row) => row.id === mountId)
      : mounted.value;
    if (mountId && mounts.length === 0)
      return err(
        new VaultStorageFailure(
          VaultStorageFailureKind.DeviceAuthorizationRequired,
        ),
      );
    for (const provider of mounts) {
      const mount: IdentityMountSync = { provider, expectedIdentityId };
      const synced = await this.syncOneMount(mount);
      if (synced.isErr()) return err(synced.error);
    }
    log.info("identity log synchronized with mounts");
    return this.loadSnapshot(expectedIdentityId);
  }

  /** Delete a removed vault's files at one identity mount: a local folder
   * through its own handle, any other provider through its connection. */
  private async deleteAtMount({
    storeId,
    provider,
  }: MountVaultDeletion): Promise<Result<MountDeletion, VaultStorageFailure>> {
    const stored = provider.provider;
    switch (stored.type) {
      case "local-folder": {
        const deleted = await this.withManager((manager) =>
          manager.delete_removed_vault_at_local_folder(
            storeId,
            stored.handleId,
          ),
        );
        return deleted.map(() => MountDeletion.Deleted);
      }
      case "local":
      case "github":
      case "oauth-file":
      case "s3": {
        const args = this.vault.providerWasmArgs(provider);
        const deleted = await this.withManager((manager) =>
          manager.delete_removed_vault_at_provider(storeId, args),
        );
        return deleted.map(() => MountDeletion.Deleted);
      }
    }
  }

  /** Union the identity log with one mount: a local folder through its own
   * handle, any other provider through the prepared storage. */
  private async syncOneMount({
    provider,
    expectedIdentityId,
  }: IdentityMountSync): Promise<
    Result<IdentityActionOutcome, VaultStorageFailure>
  > {
    const stored = provider.provider;
    const request: ScopedIdentityOperation<NookIdentityLogSyncOutcome> = {
      expectedIdentityId,
      operation: (manager) => {
        if (stored.type === "local-folder") {
          return manager.sync_identity_log_with_local_folder(stored.handleId);
        }
        const args = this.vault.providerWasmArgs(provider);
        return manager.sync_identity_log_with_provider(args);
      },
    };
    const synced = await this.withManager(request);
    return synced.map(() => IdentityActionOutcome.Completed);
  }

  private async act<T>(
    request: IdentityManagerRequest<T>,
  ): Promise<Result<IdentityActionOutcome, VaultStorageFailure>> {
    if (this.busy) return ok(IdentityActionOutcome.Completed);
    this.actionPending = true;
    this.vault.errorMsg = "";
    try {
      const done = await this.withManager(request);
      if (done.isErr()) {
        this.report(done.error);
        return err(done.error);
      }
      const expectedIdentityId =
        typeof request === "function" ? false : request.expectedIdentityId;
      const synced = await this.syncWithMounts(expectedIdentityId);
      if (synced.isErr()) this.report(synced.error);
      return synced;
    } finally {
      this.actionPending = false;
    }
  }

  /** The first vault the identity granted this browser that it does not
   * hold yet, which opens through one of the identity's providers. */
  grantedVaultElsewhere(): IdentityVaultView | false {
    const snapshot = this.snapshot;
    if (snapshot === false) return false;
    const local = this.vault.localVaults.map((entry) => entry.storeId);
    const [away] = snapshot.vaults.filter(
      (entry) =>
        entry.grantedToCurrentInstallation && !local.includes(entry.storeId),
    );
    return away ? away : false;
  }

  /** What an identity page shows when it opens: with a vault open, the log
   * is created or confirmed; without one, only the log it has is read. */
  async showPage(): Promise<
    Result<IdentityActionOutcome, VaultStorageFailure>
  > {
    return this.vault.isAuthenticated ? this.refresh() : this.loadSnapshot();
  }

  /**
   * Issue a one-time invite code. Inviting uses the identity, so its log
   * exists from here on. The open vault is registered with the identity
   * first, so the code carries its DEK; the invite then reaches every mount
   * before the joiner looks for it there.
   */
  async issueInvite({
    input,
    passphrase,
    guided,
  }: IdentityInviteIssue): Promise<Result<string, VaultStorageFailure>> {
    if (!guided) {
      const ensured = await this.refresh();
      if (ensured.isErr()) return err(ensured.error);
      const reconciled = await this.reconcileOpenVault();
      if (reconciled.isErr()) return err(reconciled.error);
    }
    const request: ScopedIdentityOperation<string> = {
      expectedIdentityId: guided ? guided.identityId : false,
      operation: async (manager) => {
        if (guided && !guided.current())
          throw new VaultStorageFailure(
            VaultStorageFailureKind.GenerationChanged,
          );
        await this.nameUnnamedInstallation(manager);
        return manager.issue_identity_invite_code(input, passphrase);
      },
    };
    const issued = await this.withManager(request);
    if (issued.isErr()) return err(issued.error);
    const synced = await this.syncWithMounts(guided || false);
    if (synced.isErr()) return err(synced.error);
    log.info("identity invite issued");
    return ok(issued.value);
  }

  async revoke(
    appId: string,
  ): Promise<Result<IdentityActionOutcome, VaultStorageFailure>> {
    const revoked = await this.act((manager) =>
      manager.revoke_identity_member(appId),
    );
    if (revoked.isErr()) return revoked;
    const refreshed = await this.vault.refreshSecretsFromSession();
    if (refreshed.isErr()) return err(refreshed.error);
    return revoked;
  }

  rename({ appId, label, receiver }: IdentityMemberRename) {
    if (!receiver)
      return this.act((manager) =>
        manager.rename_identity_member(appId, label),
      );

    const epoch = this.vault.sessionEpoch;
    const request: ScopedIdentityOperation<void> = {
      expectedIdentityId: receiver.identityId,
      operation: async (manager) => {
        const snapshot = await manager.identity_control_snapshot(
          this.providersSnapshot(),
        );
        if (
          this.vault.receivedVaultAccess !== receiver ||
          this.vault.sessionEpoch !== epoch ||
          !this.vault.deviceProtectionReady ||
          snapshot.identityId !== receiver.identityId
        )
          throw new VaultStorageFailure(
            VaultStorageFailureKind.GenerationChanged,
          );
        // The rename can be durable even when its previous publication failed.
        // In that case act() only needs to publish the existing signed change.
        const member = snapshot.members.find(
          (entry) => entry.appId === appId && entry.isCurrentInstallation,
        );
        if (!member)
          throw new VaultStorageFailure(
            VaultStorageFailureKind.GenerationChanged,
          );
        if (member.label !== label)
          await manager.rename_identity_member(appId, label);
      },
    };
    return this.act(request);
  }

  async renameKeyring({
    identityId,
    label,
  }: KeyringRename): Promise<
    Result<IdentityActionOutcome, VaultStorageFailure>
  > {
    if (this.busy) {
      return err(
        new NativeVaultStorageFailure("Another keyring action is in progress"),
      );
    }
    // Each storage operation checks the selected keyring after it enters the
    // queue, since activation can run between the local append and remote sync.
    const request: ScopedIdentityOperation<void> = {
      expectedIdentityId: identityId,
      operation: (manager) => manager.rename_identity(label),
    };
    const renamed = await this.act(request);
    await new IdentityDirectoryLoader(this.vault).reload();
    return renamed;
  }

  /**
   * Generate the words of a new recovery passphrase, to show once. Adding
   * one uses the keyring, so its log exists from here on, and the open
   * vault is registered first, so the recovery key receives its DEK. Rust
   * keeps the pending passphrase; nothing is written until it is confirmed.
   */
  async beginRecoveryPassphrase({
    label,
    strength,
  }: RecoveryPassphraseRequest): Promise<
    Result<NookRecoveryWords, VaultStorageFailure>
  > {
    const ensured = await this.refresh();
    if (ensured.isErr()) return err(ensured.error);
    const reconciled = await this.reconcileOpenVault();
    if (reconciled.isErr()) return err(reconciled.error);
    return this.withManager((manager) =>
      manager.begin_recovery_passphrase(label, strength),
    );
  }

  /**
   * Check the words typed back. Only when Rust accepts them is the
   * passphrase recorded; it then reaches every mount, where a new device
   * finds it. Accepted words are saved even when that copy fails: the list
   * shows the passphrase, and the failed copy is reported on its own so
   * the next sync can carry it. A slip is returned for the form to show.
   */
  async confirmRecoveryPassphrase(
    words: string,
  ): Promise<Result<NookRecoveryWordsCheck, VaultStorageFailure>> {
    const checked = await this.withManager((manager) =>
      manager.confirm_recovery_passphrase(words),
    );
    if (checked.isErr()) return checked;
    switch (checked.value.state) {
      case "accepted": {
        log.info("recovery passphrase added");
        const synced = await this.syncWithMounts();
        if (synced.isOk()) return checked;
        await this.loadSnapshot();
        this.report(synced.error);
        return checked;
      }
      case "empty":
      case "unknownWords":
      case "wrongWordCount":
      case "wrongWords":
        return checked;
    }
  }

  /** Drop the pending recovery passphrase and its words. It waits its turn
   * like every manager call: a flow closing while its accepted words still
   * reach the mounts must not touch the manager under that sync. */
  async cancelRecoveryPassphrase(): Promise<void> {
    const cancelled = await this.withManager(async (manager) =>
      manager.cancel_recovery_passphrase(),
    );
    if (cancelled.isErr()) log.warn("recovery passphrase cancel failed");
  }

  /** Remove a recovery passphrase: its words stop adding devices, and every
   * vault rotates before its next write. */
  async removeRecoveryPassphrase({
    id,
    label,
  }: RecoveryPassphraseRemoval): Promise<
    Result<IdentityActionOutcome, VaultStorageFailure>
  > {
    const removed = await this.act((manager) =>
      manager.remove_recovery_passphrase(id),
    );
    if (removed.isErr()) return removed;
    const request: Parameters<typeof this.vault.t>[0] = {
      key: I18N_KEYS.RecoveryPassphraseRemoved,
      replacements: { label },
    };
    this.vault.showSuccess(this.vault.t(request));
    return removed;
  }

  /**
   * Answer a device asking to join this identity. Rust approves it with
   * every vault's DEK, or denies it; the answer then reaches every mount,
   * where the asking device reads it.
   */
  async answerJoin({
    appId,
    decision,
  }: IdentityJoinAnswer): Promise<
    Result<IdentityActionOutcome, VaultStorageFailure>
  > {
    const answered = await this.act((manager) => {
      switch (decision) {
        case IdentityJoinDecision.Approve:
          return manager.approve_identity_join(appId);
        case IdentityJoinDecision.Deny:
          return manager.deny_identity_join(appId);
      }
    });
    if (answered.isErr()) return answered;
    const toast =
      decision === IdentityJoinDecision.Approve
        ? I18N_KEYS.IdentityControlJoinRequestApproved
        : I18N_KEYS.IdentityControlJoinRequestDenied;
    this.vault.showSuccess(this.vault.t(toast));
    return answered;
  }

  /** Delete a vault from the identity on every device. The removal reaches
   * the other devices through the identity mounts; this browser's copy goes
   * at once. */
  async deleteVaultEverywhere(
    storeId: string,
  ): Promise<Result<IdentityActionOutcome, VaultStorageFailure>> {
    const deleted = await this.act((manager) =>
      manager.delete_vault_everywhere(storeId),
    );
    if (deleted.isErr()) return deleted;
    // The identity log now records the removal everywhere; the vault's
    // encrypted files go from every mount too.
    const mounts = await this.withManager(
      async (manager) =>
        (await manager.identity_replication_providers(this.providersSnapshot()))
          .providers,
    );
    if (mounts.isErr()) {
      this.report(mounts.error);
      return err(mounts.error);
    }
    for (const provider of mounts.value) {
      const deletion: MountVaultDeletion = { storeId, provider };
      const removed = await this.deleteAtMount(deletion);
      if (removed.isErr()) {
        this.report(removed.error);
        return err(removed.error);
      }
    }
    const refreshed = await this.vault.refreshLocalVaultCatalog();
    if (refreshed.isErr()) {
      this.vault.errorMsg = this.vault.t(refreshed.error.translationKey);
      return err(refreshed.error);
    }
    this.vault.showSuccess(this.vault.t(I18N_KEYS.ToastsVaultDeleted));
    return deleted;
  }

  /** Drop the identity mount of a provider row the user removed. */
  async unmount(
    provider: StorageProvider,
  ): Promise<Result<IdentityActionOutcome, VaultStorageFailure>> {
    const row = $state.snapshot(provider);
    const removed = await this.withManager((manager) =>
      manager.remove_identity_provider_mount(row),
    );
    if (removed.isErr()) return err(removed.error);
    return removed.value ? this.syncWithMounts() : this.loadSnapshot();
  }

  /** Bring the open vault in line with identity revocations and key epochs. */
  async reconcileOpenVault(): Promise<
    Result<IdentityActionOutcome, VaultStorageFailure>
  > {
    const changed = await this.withManager((manager) =>
      manager.reconcile_open_vault_with_identity_log(),
    );
    if (changed.isErr()) return err(changed.error);
    if (!changed.value) return ok(IdentityActionOutcome.Completed);
    return this.syncWithMounts();
  }

  /**
   * After a vault opens or syncs: create or confirm the identity log, union
   * it with every mount, then apply identity revocations and key epochs to
   * the open vault. With no vault open, looking at the identity changes
   * nothing: the log it has is projected, and a fresh identity keeps none
   * until it is used, so an approved join can still adopt it.
   */
  async followOpenVault(): Promise<
    Result<IdentityActionOutcome, VaultStorageFailure>
  > {
    if (!this.vault.isAuthenticated) return this.loadSnapshot();
    const refreshed = await this.refresh();
    if (refreshed.isErr()) return refreshed;
    const named = await this.withManager((manager) =>
      this.nameUnnamedInstallation(manager),
    );
    if (named.isErr()) return err(named.error);
    const synced = await this.syncWithMounts();
    if (synced.isErr()) return synced;
    return this.reconcileOpenVault();
  }

  /** This app signed itself into an identity with an invite: load its
   * mounts and the vaults the invite granted. */
  async followInviteJoin(
    identityLabel: string,
  ): Promise<Result<IdentityActionOutcome, VaultStorageFailure>> {
    this.join = { kind: IdentityJoinKind.Joined, identityLabel };
    const providerLoad: Parameters<typeof this.vault.loadProviders>[0] = {
      ensureLocalRow: false,
    };
    const loaded = await this.vault.loadProviders(providerLoad);
    if (loaded.isErr()) return err(loaded.error);
    const receipt = this.vault.receivedVaultAccess;
    return this.syncWithMounts(receipt ? receipt.identityId : false);
  }

  /** Open a vault the identity granted this app, from an identity mount.
   * The keyring is busy until the vault is open, so its rows and Open stay
   * disabled: a second press would queue another open that lands after
   * whatever the person did next, such as switching to another vault. */
  async openVault(
    storeId: string,
  ): Promise<
    Result<IdentityActionOutcome, VaultStorageFailure | OAuthFailure>
  > {
    this.actionPending = true;
    try {
      const opened = await this.openGrantedVault(storeId);
      if (opened.isErr()) {
        const failure = opened.error;
        const warning: Parameters<typeof log.warnWithContext>[0] = {
          message: "granted vault open failed",
          serializedContext: JSON.stringify(
            failure.report(I18N_KEYS.ErrorsVaultConnectionFailed),
          ),
        };
        log.warnWithContext(warning);
      }
      return opened;
    } finally {
      this.actionPending = false;
    }
  }

  private async openGrantedVault(
    storeId: string,
  ): Promise<
    Result<IdentityActionOutcome, VaultStorageFailure | OAuthFailure>
  > {
    const receipt = this.vault.receivedVaultAccess;
    const epoch = this.vault.sessionEpoch;
    const current = (): boolean =>
      this.vault.sessionEpoch === epoch &&
      (!receipt ||
        (this.vault.receivedVaultAccess === receipt &&
          this.vault.deviceProtectionReady));
    const expectedIdentityId = receipt ? receipt.identityId : false;
    const pageSize = this.vault.secretPageSize;
    // Rust reads the vault through the row: a local folder's records come
    // from the folder, any other row opens its connection.
    const connect: ScopedIdentityOperation<NookSecretPage> = {
      expectedIdentityId,
      operation: async (manager) => {
        const saved = await manager.load_auth_providers_snapshot();
        if (!current()) throw new Error("The unlocked device changed");
        const row = manager.identity_vault_provider(saved, storeId);
        return manager.connect_identity_vault_by_row(row, storeId, pageSize);
      },
    };
    const page = await this.withManager(connect);
    if (page.isErr()) return err(page.error);
    if (!current()) {
      page.value.free();
      return err(
        new VaultStorageFailure(VaultStorageFailureKind.GenerationChanged),
      );
    }
    const request: Parameters<typeof this.completeVaultConnect>[0] = {
      page: page.value,
      current,
    };
    return this.completeVaultConnect(request);
  }

  /** Finish a vault opened through the identity like any connected vault. */
  private async completeVaultConnect({
    page,
    current,
  }: GrantedVaultConnection): Promise<
    Result<IdentityActionOutcome, VaultStorageFailure | OAuthFailure>
  > {
    const vault = this.vault;
    const connected: Parameters<typeof vault.applyConnectedSecretPage>[0] = {
      page,
      query: "",
    };
    vault.applyConnectedSecretPage(connected);
    const steps = [
      () => vault.refreshLocalVaultCatalog(),
      () => vault.syncActiveVaultStoreIdToAuth(),
      () => vault.hydrateMultiDeviceState(),
    ];
    for (const step of steps) {
      const done = await step();
      if (done.isErr()) return err(done.error);
      if (!current())
        return err(
          new VaultStorageFailure(VaultStorageFailureKind.GenerationChanged),
        );
    }
    const unlocked = vault.markVaultUnlocked();
    if (unlocked.isErr()) return err(unlocked.error);
    this.join = { kind: IdentityJoinKind.Idle };
    vault.startIdleSessionTracking();
    vault.startVaultSync();
    return ok(IdentityActionOutcome.Completed);
  }
}
