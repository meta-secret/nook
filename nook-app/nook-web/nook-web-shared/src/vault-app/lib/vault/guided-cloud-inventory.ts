import { err, type Result } from "neverthrow";
import {
  bind_google_drive_folder,
  create_github_backup_repository,
  ProviderFailureCode,
  provider_failure_code,
  draft_storage_args,
  existing_google_drive_vault_folder_id,
  list_remote_vaults,
  provider_failure_translation_key,
  type CredentialCheckReport,
  type IdentityDecision,
  type NookRemoteSource,
  type ProviderDraft,
  type ProviderIdentityChoice,
  type ProviderVaultSummary,
} from "$app-wasm";
import { I18N_KEYS } from "../../../generated/i18n-keys";
import type { ListedVaults } from "$lib/components/provider-vaults/drive-vault-inventory";
import type { VaultState } from "$lib/vault.svelte";
import { AccessCheckActions } from "./access-check";
import {
  FirstRunActions,
  FirstRunConnectionKind,
  FirstRunInventoryKind,
} from "./first-run";
import {
  IdentityPlanActions,
  IdentityPlanOutcomeKind,
  type IdentityPlanRun,
} from "./identity-plan-actions";
import { ProviderPersistenceActions } from "./provider-persistence.svelte";
import { ActiveVaultKind } from "./state/provider.svelte";
import { WorkspaceSection } from "./state/ui.svelte";

type InventoryFailure = { readonly kind: "failed"; readonly failure: string };
export type GuidedInventoryRead =
  | { readonly kind: "loaded"; readonly listing: ListedVaults }
  | { readonly kind: "unaddressed" | "repositoryUnavailable" | "stale" }
  | InventoryFailure;
export type GuidedInventoryAction =
  | { readonly kind: "refresh" | "opened" | "waiting" | "stale" }
  | InventoryFailure;

/** A read and the actions on its results are tied to the same staged account. */
export class GuidedCloudInventory {
  private readonly draft: ProviderDraft;
  private readonly source: NookRemoteSource | false;
  private listing: ListedVaults | undefined;
  private readonly access: AccessCheckActions;
  private repositoryUnavailable = false;
  private closed = false;
  private readGeneration = 0;

  constructor(
    private readonly vault: VaultState,
    draft: ProviderDraft,
  ) {
    this.access = new AccessCheckActions(vault);
    this.draft = draft;
    this.source = this.readSource(draft);
  }

  private readSource(draft: ProviderDraft): NookRemoteSource | false {
    if (draft.type === "oauth-file" && draft.preset === "google-drive") {
      const connection = FirstRunActions.driveConnection(draft);
      return (
        connection.kind === FirstRunConnectionKind.Connected &&
        connection.source
      );
    }
    const staged = draft_storage_args(draft);
    if (staged.state !== "ready") return false;
    const { connection } = staged;
    switch (connection.mode) {
      case "github":
        return {
          kind: "github",
          repo: connection.repo,
          token: connection.token,
        };
      case "icloud":
        return {
          kind: "iCloud",
          shareTarget: connection.shareTarget,
          token: connection.token,
        };
      case "s3":
        return { kind: "s3", configuration: connection.connection };
      default:
        return false;
    }
  }

  close(): void {
    this.closed = true;
    this.access.clearKeyring();
  }

  private current(): boolean {
    return !this.closed && this.vault.providerDraft === this.draft;
  }

  private failed(key: string): InventoryFailure {
    return { kind: "failed", failure: this.vault.t(key) };
  }

  async read(): Promise<GuidedInventoryRead> {
    const generation = ++this.readGeneration;
    const current = () => this.current() && this.readGeneration === generation;
    this.access.clearKeyring();
    this.repositoryUnavailable = false;
    this.listing = undefined;
    if (!current()) return { kind: "stale" };
    const source = this.source;
    if (!source) {
      const draft = this.draft;
      return draft.type === "oauth-file" &&
        draft.preset === "icloud" &&
        draft.signIn.state === "signedIn" &&
        draft.share.state === "unbound"
        ? { kind: "unaddressed" }
        : this.failed(I18N_KEYS.ErrorsVaultConnectionFailed);
    }
    try {
      let listing: ListedVaults;
      switch (source.kind) {
        case "googleDrive":
        case "s3": {
          const read = await new FirstRunActions(this.vault).listVaults(source);
          if (!current()) return { kind: "stale" };
          if (read.kind === FirstRunInventoryKind.Failed)
            return this.failed(read.failure);
          listing = read.listing;
          break;
        }
        case "github":
        case "iCloud":
          listing = await list_remote_vaults(source, this.vault.deviceId);
          break;
        case "localFolder":
          return this.failed(I18N_KEYS.ErrorsVaultConnectionFailed);
      }
      if (!current()) return { kind: "stale" };
      this.listing = listing;
      return { kind: "loaded", listing };
    } catch (failure) {
      if (!current()) return { kind: "stale" };
      const request: Parameters<typeof provider_failure_translation_key>[0] = {
        message: failure instanceof Error ? failure.message : String(failure),
        operationFailedKey: I18N_KEYS.CloudInventoryFailed,
      };
      if (
        source.kind === "github" &&
        provider_failure_code(request.message) ===
          ProviderFailureCode.GitHubRepositoryNotFound
      ) {
        this.repositoryUnavailable = true;
        return { kind: "repositoryUnavailable" };
      }
      return this.failed(provider_failure_translation_key(request));
    }
  }

  /** Creation is authorized only by a fresh read of this exact repo. A
   * collision leaves the source unverified until it is read again. */
  async createRepository(): Promise<GuidedInventoryAction> {
    const source = this.source;
    if (
      !this.current() ||
      !this.repositoryUnavailable ||
      !source ||
      source.kind !== "github"
    )
      return { kind: "stale" };
    this.repositoryUnavailable = false;
    try {
      await create_github_backup_repository(source.token, source.repo);
      return this.current() ? { kind: "refresh" } : { kind: "stale" };
    } catch (failure) {
      if (!this.current()) return { kind: "stale" };
      const request: Parameters<typeof provider_failure_translation_key>[0] = {
        message: failure instanceof Error ? failure.message : String(failure),
        operationFailedKey: I18N_KEYS.CloudInventoryFailed,
      };
      return this.failed(provider_failure_translation_key(request));
    }
  }

  private listedIdentity(id: string): boolean {
    const listing = this.listing;
    return Boolean(
      listing &&
      (listing.identities.some((row) => row.identity.identityId === id) ||
        listing.vaults.some((row) => row.identity.identityId === id)),
    );
  }

  async check(
    choice: ProviderIdentityChoice,
  ): Promise<Result<CredentialCheckReport, string>> {
    if (
      !this.current() ||
      !this.source ||
      !this.listedIdentity(choice.identity.identityId)
    ) {
      return err(this.vault.t(I18N_KEYS.AccessCheckPasskeyFailed));
    }
    const source: Parameters<AccessCheckActions["checkKeyring"]>[0] = {
      kind: "remote",
      source: this.source,
    };
    const generation = this.readGeneration;
    const checked = await this.access.checkKeyring(source);
    if (!this.current() || generation !== this.readGeneration)
      return err(this.vault.t(I18N_KEYS.AccessCheckPasskeyFailed));
    return checked.mapErr((failure) => this.vault.t(failure.translationKey));
  }

  canOpen(summary: ProviderVaultSummary): boolean {
    const row = this.listing?.vaults.find(
      (vault) => vault.storeId === summary.storeId,
    );
    return Boolean(
      this.current() &&
      this.vault.isAuthenticated &&
      row &&
      (row.access.state === "syncs" || row.access.state === "granted"),
    );
  }

  async open(summary: ProviderVaultSummary): Promise<GuidedInventoryAction> {
    if (!this.source || !this.canOpen(summary)) return { kind: "stale" };
    const vault = this.vault;
    if (
      vault.activeVault.kind !== ActiveVaultKind.Open ||
      vault.activeVault.storeId !== summary.storeId
    ) {
      const origin = window.location.href;
      const section = vault.workspaceSection;
      const selected: NonNullable<
        Parameters<typeof vault.identityControl.openVault>[1]
      > = {
        source: this.source,
        current: () => this.current() && window.location.href === origin,
      };
      const opened = await vault.identityControl.openVault(
        summary.storeId,
        selected,
      );
      if (opened.isErr())
        return this.current()
          ? this.failed(opened.error.translationKey)
          : { kind: "stale" };
      if (
        window.location.href !== origin ||
        vault.workspaceSection !== section ||
        vault.providerDraft !== this.draft
      )
        return { kind: "stale" };
    }
    if (
      !vault.isAuthenticated ||
      vault.activeVault.kind !== ActiveVaultKind.Open ||
      vault.activeVault.storeId !== summary.storeId
    )
      return this.failed(I18N_KEYS.ErrorsVaultConnectionFailed);
    vault.cancelProviderSetup();
    vault.cancelAddProvider();
    vault.openSection(WorkspaceSection.Vault);
    return { kind: "opened" };
  }

  async act(
    choice: ProviderIdentityChoice,
    decision: IdentityDecision,
  ): Promise<GuidedInventoryAction> {
    if (
      !this.current() ||
      !this.source ||
      !this.listedIdentity(choice.identity.identityId)
    )
      return { kind: "stale" };
    const run: IdentityPlanRun = {
      source: { kind: "remote", source: this.source },
      planned: [{ choice, decision }],
    };
    const acted = await new IdentityPlanActions(this.vault, () =>
      this.current(),
    ).run(run);
    if (!this.current()) return { kind: "stale" };
    if (acted.isErr())
      return { kind: "failed", failure: acted.error.message(this.vault) };
    switch (acted.value.kind) {
      case IdentityPlanOutcomeKind.WaitsForKey:
      case IdentityPlanOutcomeKind.RecoveryWordsNext:
        return { kind: "waiting" };
      case IdentityPlanOutcomeKind.Applied:
        if (
          decision !== "finishJoining" &&
          decision !== "addToBrowser" &&
          decision !== "addWithPasskeyInUse"
        )
          return { kind: "refresh" };
        break;
      case IdentityPlanOutcomeKind.AddedBeside:
        break;
    }
    const saved = await this.finishRecovery(choice.identity.identityId);
    if (saved) return { kind: "opened" };
    return this.current()
      ? { kind: "failed", failure: this.vault.errorMsg }
      : { kind: "stale" };
  }

  /** Seal the selected account solely for the identity that Rust admitted. */
  async finishRecovery(identityId: string): Promise<boolean> {
    if (!this.current() || !this.source || !this.listedIdentity(identityId))
      return false;
    const vault = this.vault;
    let draft = this.draft;
    try {
      if (this.source.kind === "googleDrive") {
        const id = await existing_google_drive_vault_folder_id(
          this.source.accessToken,
        );
        if (!this.current()) return false;
        const binding: Parameters<typeof bind_google_drive_folder>[0] = {
          draft,
          folderId: id,
        };
        draft = bind_google_drive_folder(binding);
      }
      const persistence = new ProviderPersistenceActions(vault);
      const selected: NonNullable<
        Parameters<typeof persistence.saveProviderForAddedIdentity>[1]
      > = {
        draft,
        current: () => this.current(),
        existing: false,
      };
      const saved = await persistence.saveProviderForAddedIdentity(
        identityId,
        selected,
      );
      if (!this.current()) return false;
      if (saved.isErr()) {
        vault.errorMsg = vault.t(saved.error.translationKey);
        return false;
      }
      vault.cancelProviderSetup();
      vault.cancelAddProvider();
      vault.openSection(WorkspaceSection.Identities);
      return true;
    } catch {
      if (this.current())
        vault.errorMsg = vault.t(I18N_KEYS.ErrorsVaultConnectionFailed);
      return false;
    }
  }
}
