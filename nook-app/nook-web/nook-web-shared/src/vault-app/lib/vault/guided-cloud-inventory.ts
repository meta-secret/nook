import { err, type Result } from "neverthrow";
import {
  create_github_backup_repository,
  ProviderFailureCode,
  provider_failure_code,
  draft_storage_args,
  list_remote_vaults,
  provider_failure_translation_key,
  type CredentialCheckReport,
  type IdentityDecision,
  type NookRemoteSource,
  type ProviderDraft,
  type ProviderIdentityChoice,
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
import { saveAdmittedKeyringCloud } from "./guided-keyring-cloud";
import { WorkspaceSection } from "./state/ui.svelte";

type InventoryFailure = { readonly kind: "failed"; readonly failure: string };
export type GuidedInventoryRead =
  | { readonly kind: "loaded"; readonly listing: ListedVaults }
  | { readonly kind: "unaddressed" | "repositoryUnavailable" | "stale" }
  | InventoryFailure;
type PendingConnection = { identityId: string; epoch: number };
export type GuidedInventoryAction =
  | { readonly kind: "connectionFailed"; readonly failure: string }
  | { readonly kind: "refresh" | "connected" | "waiting" | "stale" }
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
  private admitted: PendingConnection | false = false;
  private saving = false;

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
    this.admitted = false;
    this.access.clearKeyring();
  }

  private current(): boolean {
    return !this.closed && this.vault.providerDraft === this.draft;
  }

  private failed(key: string): InventoryFailure {
    return { kind: "failed", failure: this.vault.t(key) };
  }

  async read(): Promise<GuidedInventoryRead> {
    if (this.admitted) return { kind: "stale" };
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

  async act(
    choice: ProviderIdentityChoice,
    decision: IdentityDecision,
  ): Promise<GuidedInventoryAction> {
    if (
      this.admitted ||
      !this.current() ||
      !this.source ||
      !this.listedIdentity(choice.identity.identityId)
    )
      return { kind: "stale" };
    const run: IdentityPlanRun = {
      source: { kind: "remote", source: this.source },
      planned: [{ choice, decision }],
      guidedDraft: this.draft,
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
    return this.connectAdmitted(choice.identity.identityId);
  }

  /** Only a completed native admission or accepted recovery reaches this point. */
  async connectAdmitted(identityId: string): Promise<GuidedInventoryAction> {
    if (this.admitted || !this.current() || !this.listedIdentity(identityId))
      return { kind: "stale" };
    this.admitted = { identityId, epoch: this.vault.sessionEpoch };
    return this.retryConnection();
  }

  /** A failed cloud write can be retried without repeating key registration. */
  async retryConnection(): Promise<GuidedInventoryAction> {
    const admission = this.admitted;
    const source = this.source;
    if (!admission || !source || this.saving) return { kind: "stale" };
    const vault = this.vault;
    const current = () =>
      this.current() &&
      this.admitted === admission &&
      admission.epoch === vault.sessionEpoch;
    if (!current()) return { kind: "stale" };
    this.saving = true;
    try {
      const request: Parameters<typeof saveAdmittedKeyringCloud>[1] = {
        draft: this.draft,
        source,
        identityId: admission.identityId,
        current,
      };
      const saved = await saveAdmittedKeyringCloud(vault, request);
      if (!current()) return { kind: "stale" };
      if (saved.isErr())
        return {
          kind: "connectionFailed",
          failure: vault.t(saved.error.translationKey),
        };
      this.admitted = false;
      vault.cancelProviderSetup();
      vault.cancelAddProvider();
      vault.openSection(WorkspaceSection.Identities);
      return { kind: "connected" };
    } finally {
      this.saving = false;
    }
  }
}
