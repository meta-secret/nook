import { OperationFailure } from "$lib/runtime/storage-failure";
import { err, type Result } from "neverthrow";
import {
  create_github_backup_repository,
  GitHubRepositoryOutcome,
  github_repository_outcome,
  draft_storage_args,
  list_remote_vaults,
  type CredentialCheckReport,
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
  ProviderInventoryAction,
  ProviderInventoryDiagnostics,
} from "./first-run";
import {
  IdentityPlanActions,
  IdentityJoinActions,
  IdentityPlanOutcomeKind,
  type IdentityPlanRun,
  type IdentityActionScope,
} from "./identity-plan-actions";
import {
  type PlannedDecision,
  identityChoices,
  IdentityDecisionText,
} from "$lib/components/provider-vaults/identity-plan.svelte";
import { GuidedKeyringInviteActions } from "./guided-keyring-invite";
import { saveAdmittedKeyringCloud } from "./guided-keyring-cloud";
import { FirstRunStage, WorkspaceSection } from "./state/ui.svelte";

export enum GuidedInventoryKind {
  Loaded = "loaded",
  Unaddressed = "unaddressed",
  RepositoryUnavailable = "repositoryUnavailable",
  Stale = "stale",
  Failed = "failed",
  ConnectionFailed = "connectionFailed",
  Refresh = "refresh",
  Connected = "connected",
  Waiting = "waiting",
}

type InventoryFailure = {
  readonly kind: GuidedInventoryKind.Failed;
  readonly failure: string;
};
export type GuidedInventoryRead =
  | {
      readonly kind: GuidedInventoryKind.Loaded;
      readonly listing: ListedVaults;
    }
  | {
      readonly kind:
        | GuidedInventoryKind.Unaddressed
        | GuidedInventoryKind.RepositoryUnavailable
        | GuidedInventoryKind.Stale;
    }
  | InventoryFailure;
type PendingConnection = { identityId: string; epoch: number };
export type GuidedInventoryAction =
  | {
      readonly kind: GuidedInventoryKind.ConnectionFailed;
      readonly failure: string;
    }
  | {
      readonly kind:
        | GuidedInventoryKind.Refresh
        | GuidedInventoryKind.Connected
        | GuidedInventoryKind.Waiting
        | GuidedInventoryKind.Stale;
    }
  | InventoryFailure;

/** A read and the actions on its results are tied to the same staged account. */
export type GuidedCloudInventorySource = {
  vault: VaultState;
  draft: ProviderDraft;
};

export class GuidedCloudInventory {
  private readonly vault: VaultState;
  private readonly draft: ProviderDraft;
  private readonly source: NookRemoteSource | false;
  private listing: ListedVaults | false = false;
  private readonly access: AccessCheckActions;
  private repositoryUnavailable = false;
  private closed = false;
  private readGeneration = 0;
  private checkedReports: CredentialCheckReport[] = [];
  private using = false;
  private admitted: PendingConnection | false = false;
  private saving = false;

  constructor({ vault, draft }: GuidedCloudInventorySource) {
    this.vault = vault;
    this.access = new AccessCheckActions(vault);
    this.draft = draft;
    this.source = GuidedCloudInventory.readSource(draft);
  }

  /** A named source survives the session change when joining with a new key. */
  static readSource(draft: ProviderDraft): NookRemoteSource | false {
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
      case "google-drive":
      case "local":
        return false;
    }
  }

  close(): void {
    this.closed = true;
    this.admitted = false;
    this.clearChecks();
  }

  clearChecks(): void {
    this.access.clearKeyring();
    this.checkedReports = [];
  }

  get isClosed(): boolean {
    return this.closed;
  }

  get discovering(): boolean {
    return (
      this.vault.firstRun === FirstRunStage.Discover &&
      !this.vault.isAuthenticated
    );
  }

  /** A protected setup key is not yet a selected keyring. */
  get identityInUse(): boolean {
    return !this.discovering && this.vault.identityInUse;
  }

  /** Only a native member standing offers the invitation path. */
  canUse(choice: ProviderIdentityChoice): boolean {
    const { setup, standing } = choice;
    if (this.discovering)
      return setup.kind === "continue" && setup.decision === "finishJoining";
    if (setup.kind === "inUse") return standing.kind === "thisBrowser";
    if (setup.kind !== "continue") return false;
    if (standing.kind === "thisBrowser")
      return setup.decision === "finishJoining";
    return (
      (standing.kind === "openedByPasskey" ||
        standing.kind === "passkeyInUse") &&
      (setup.decision === "addToBrowser" ||
        setup.decision === "addWithPasskeyInUse")
    );
  }

  private current(): boolean {
    return !this.closed && this.vault.providerDraft === this.draft;
  }

  private failed(key: string): InventoryFailure {
    return { kind: GuidedInventoryKind.Failed, failure: this.vault.t(key) };
  }

  async read(): Promise<GuidedInventoryRead> {
    if (this.admitted) return { kind: GuidedInventoryKind.Stale };
    const generation = ++this.readGeneration;
    const current = () => this.current() && this.readGeneration === generation;
    this.access.clearKeyring();
    this.checkedReports = [];
    this.repositoryUnavailable = false;
    this.listing = false;
    if (!current()) return { kind: GuidedInventoryKind.Stale };
    const source = this.source;
    if (!source) {
      const draft = this.draft;
      return draft.type === "oauth-file" &&
        draft.preset === "icloud" &&
        draft.signIn.state === "signedIn" &&
        draft.share.state === "unbound"
        ? { kind: GuidedInventoryKind.Unaddressed }
        : this.failed(I18N_KEYS.ErrorsVaultConnectionFailed);
    }
    try {
      let listing: ListedVaults;
      switch (source.kind) {
        case "googleDrive":
        case "s3": {
          const read = await new FirstRunActions(this.vault).listVaults(source);
          if (!current()) return { kind: GuidedInventoryKind.Stale };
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
      if (!current()) return { kind: GuidedInventoryKind.Stale };
      this.listing = listing;
      return { kind: GuidedInventoryKind.Loaded, listing };
    } catch (failure) {
      if (!current()) return { kind: GuidedInventoryKind.Stale };
      const caught = OperationFailure.caught(failure);
      const report = caught.report(I18N_KEYS.CloudInventoryFailed);
      const warning: Parameters<typeof ProviderInventoryDiagnostics.record>[0] =
        {
          provider: source.kind,
          action: ProviderInventoryAction.List,
          report,
        };
      ProviderInventoryDiagnostics.record(warning);
      if (
        source.kind === "github" &&
        github_repository_outcome(caught.failure) ===
          GitHubRepositoryOutcome.NotFound
      ) {
        this.repositoryUnavailable = true;
        return { kind: GuidedInventoryKind.RepositoryUnavailable };
      }
      return this.failed(report.messageKey);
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
      return { kind: GuidedInventoryKind.Stale };
    this.repositoryUnavailable = false;
    try {
      await create_github_backup_repository(source.token, source.repo);
      return this.current()
        ? { kind: GuidedInventoryKind.Refresh }
        : { kind: GuidedInventoryKind.Stale };
    } catch (failure) {
      if (!this.current()) return { kind: GuidedInventoryKind.Stale };
      const report = OperationFailure.caught(failure).report(
        I18N_KEYS.CloudInventoryFailed,
      );
      const warning: Parameters<typeof ProviderInventoryDiagnostics.record>[0] =
        {
          provider: source.kind,
          action: ProviderInventoryAction.CreateRepository,
          report,
        };
      ProviderInventoryDiagnostics.record(warning);
      return this.failed(report.messageKey);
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
      this.discovering ||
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
    const epoch = this.vault.identityControl.evidenceEpoch;
    this.checkedReports = [];
    const checked = await this.access.checkKeyring(source);
    if (
      !this.current() ||
      generation !== this.readGeneration ||
      epoch !== this.vault.identityControl.evidenceEpoch
    )
      return err(this.vault.t(I18N_KEYS.AccessCheckPasskeyFailed));
    this.checkedReports = checked.isOk() ? [checked.value] : [];
    return checked.mapErr((failure) => this.vault.t(failure.translationKey));
  }

  async use(selected: ProviderIdentityChoice): Promise<GuidedInventoryAction> {
    const vault = this.vault,
      listing = this.listing,
      source = this.source;
    if (this.using || this.admitted || !source || !listing || !this.current())
      return { kind: GuidedInventoryKind.Stale };
    const request: Parameters<typeof identityChoices>[0] = {
      ...listing,
      checks: this.checkedReports,
      authenticated: this.identityInUse,
    };
    const listed = identityChoices(request);
    if (listed.isErr()) return this.failed(listed.error.translationKey);
    const choice = listed.value.find(
      (entry) => entry.identity.identityId === selected.identity.identityId,
    );
    if (!choice || !this.canUse(choice))
      return { kind: GuidedInventoryKind.Stale };
    const epoch = vault.sessionEpoch,
      generation = this.readGeneration;
    const current = () =>
      this.current() &&
      vault.sessionEpoch === epoch &&
      this.readGeneration === generation;
    this.using = true;
    try {
      if (this.discovering) return await this.finishDiscovery(choice);
      let switchIdentity = false;
      if (choice.setup.kind === "continue") {
        const plan: IdentityPlanRun = {
          source: { kind: "remote", source },
          planned: [{ choice, decision: choice.setup.decision }],
        };
        const scope: IdentityActionScope = { vault, current };
        const applied = await new IdentityPlanActions(scope).run(plan);
        if (!current()) return { kind: GuidedInventoryKind.Stale };
        if (applied.isErr())
          return {
            kind: GuidedInventoryKind.Failed,
            failure: applied.error.message(vault),
          };
        if (
          applied.value.kind !== IdentityPlanOutcomeKind.AddedBeside &&
          applied.value.kind !== IdentityPlanOutcomeKind.Applied
        )
          return { kind: GuidedInventoryKind.Stale };
        switchIdentity =
          applied.value.kind === IdentityPlanOutcomeKind.AddedBeside;
      }
      const handoff: Parameters<GuidedKeyringInviteActions["begin"]>[0] = {
        identityId: choice.identity.identityId,
        label: new IdentityDecisionText(vault).name(choice),
        switchIdentity,
        cloud: { source, draft: this.draft },
      };
      await new GuidedKeyringInviteActions(vault).begin(handoff);
      return { kind: GuidedInventoryKind.Connected };
    } catch {
      return current()
        ? this.failed(I18N_KEYS.ExtensionCompanionUseIdentityFailed)
        : { kind: GuidedInventoryKind.Stale };
    } finally {
      this.using = false;
    }
  }

  /** Rust re-reads the selected log and admits only an actual member.
   * The invite step will load the keyring and seal this source without opening a vault. */
  private async finishDiscovery(
    choice: ProviderIdentityChoice,
  ): Promise<GuidedInventoryAction> {
    if (!this.source) return { kind: GuidedInventoryKind.Stale };
    const epoch = this.vault.sessionEpoch;
    const generation = this.readGeneration;
    const scope: IdentityActionScope = {
      vault: this.vault,
      current: () =>
        this.current() &&
        this.discovering &&
        this.vault.sessionEpoch === epoch &&
        this.readGeneration === generation,
    };
    const join: Parameters<IdentityJoinActions["admit"]>[0] = {
      identityId: choice.identity.identityId,
      label: new IdentityDecisionText(this.vault).name(choice),
      source: { kind: "remote", source: this.source },
    };
    const result = await new IdentityJoinActions(scope).admit(join);
    if (!scope.current()) return { kind: GuidedInventoryKind.Stale };
    if (result.isErr())
      return {
        kind: GuidedInventoryKind.Failed,
        failure: result.error.message(this.vault),
      };
    return this.connectAdmitted(join.identityId);
  }

  async act({
    choice,
    decision,
  }: PlannedDecision): Promise<GuidedInventoryAction> {
    if (
      this.admitted ||
      !this.current() ||
      !this.source ||
      !this.listedIdentity(choice.identity.identityId)
    )
      return { kind: GuidedInventoryKind.Stale };
    if (this.discovering) {
      if (decision === "finishJoining") return this.finishDiscovery(choice);
      if (decision !== "askToJoin" && decision !== "recoverWithPassphrase")
        return { kind: GuidedInventoryKind.Stale };
    }
    const run: IdentityPlanRun = {
      source: { kind: "remote", source: this.source },
      planned: [{ choice, decision }],
      guidedDraft: this.draft,
    };
    const scope: IdentityActionScope = {
      vault: this.vault,
      current: () => this.current(),
    };
    const acted = await new IdentityPlanActions(scope).run(run);
    if (!this.current()) return { kind: GuidedInventoryKind.Stale };
    if (acted.isErr())
      return {
        kind: GuidedInventoryKind.Failed,
        failure: acted.error.message(this.vault),
      };
    switch (acted.value.kind) {
      case IdentityPlanOutcomeKind.WaitsForKey:
      case IdentityPlanOutcomeKind.RecoveryWordsNext:
        return { kind: GuidedInventoryKind.Waiting };
      case IdentityPlanOutcomeKind.Applied:
        if (
          decision !== "finishJoining" &&
          decision !== "addToBrowser" &&
          decision !== "addWithPasskeyInUse"
        )
          return { kind: GuidedInventoryKind.Refresh };
        break;
      case IdentityPlanOutcomeKind.AddedBeside:
        break;
    }
    return this.connectAdmitted(choice.identity.identityId);
  }

  /** Only a completed native admission or accepted recovery reaches this point. */
  async connectAdmitted(identityId: string): Promise<GuidedInventoryAction> {
    if (this.admitted || !this.current() || !this.listedIdentity(identityId))
      return { kind: GuidedInventoryKind.Stale };
    if (this.discovering) {
      if (!this.listing || !this.source)
        return { kind: GuidedInventoryKind.Stale };
      const request: Parameters<typeof identityChoices>[0] = {
        ...this.listing,
        checks: this.checkedReports,
        authenticated: false,
      };
      const choices = identityChoices(request);
      if (choices.isErr()) return this.failed(choices.error.translationKey);
      const selected = choices.value.find(
        (choice) => choice.identity.identityId === identityId,
      );
      if (!selected) return { kind: GuidedInventoryKind.Stale };
      const handoff: Parameters<GuidedKeyringInviteActions["begin"]>[0] = {
        identityId,
        label: new IdentityDecisionText(this.vault).name(selected),
        switchIdentity: false,
        cloud: { source: this.source, draft: this.draft },
      };
      this.vault.firstRun = FirstRunStage.Off;
      await new GuidedKeyringInviteActions(this.vault).begin(handoff);
      return { kind: GuidedInventoryKind.Connected };
    }
    this.admitted = { identityId, epoch: this.vault.sessionEpoch };
    return this.retryConnection();
  }

  /** A failed cloud write can be retried without repeating key registration. */
  async retryConnection(): Promise<GuidedInventoryAction> {
    const admission = this.admitted;
    const source = this.source;
    if (!admission || !source || this.saving)
      return { kind: GuidedInventoryKind.Stale };
    const vault = this.vault;
    const current = () =>
      this.current() &&
      this.admitted === admission &&
      admission.epoch === vault.sessionEpoch;
    if (!current()) return { kind: GuidedInventoryKind.Stale };
    this.saving = true;
    try {
      const request: Parameters<typeof saveAdmittedKeyringCloud>[0] = {
        vault,
        draft: this.draft,
        source,
        identityId: admission.identityId,
        current,
      };
      const saved = await saveAdmittedKeyringCloud(request);
      if (!current()) return { kind: GuidedInventoryKind.Stale };
      if (saved.isErr())
        return {
          kind: GuidedInventoryKind.ConnectionFailed,
          failure: vault.t(saved.error.translationKey),
        };
      this.admitted = false;
      vault.cancelProviderSetup();
      vault.cancelAddProvider();
      vault.openSection(WorkspaceSection.Identities);
      return { kind: GuidedInventoryKind.Connected };
    } finally {
      this.saving = false;
    }
  }
}
