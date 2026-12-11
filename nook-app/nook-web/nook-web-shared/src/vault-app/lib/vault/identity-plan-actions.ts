import { Match } from "effect";
import { browserLogRuntime } from "$lib/runtime/log";
import { OperationFailure } from "$lib/runtime/storage-failure";
import { err, ok, type Result } from "neverthrow";
import {
  DeviceProtectionStatus,
  type AddedIdentitySelection,
  type NookIdentityJoinCompletion,
  type ProviderDraft,
  type NookProviderSource,
  type NookVaultManager,
} from "$app-wasm";
import {
  IdentityDecisionText,
  type PlannedDecision,
} from "$lib/components/provider-vaults/identity-plan.svelte";
import { IdentityDirectoryLoader } from "$lib/components/identities/identity-directory-loader.svelte";
import type { VaultState } from "$lib/vault.svelte";
import {
  IdentityJoinPurpose,
  IdentityJoinWaitKind,
  KeyringRecoveryKind,
  type IdentityJoinIntent,
  type WaitingIdentityJoin,
} from "$lib/vault/identity-join-wait";
import { NewIdentityStage } from "$lib/vault/state/ui.svelte";
import { StagedKeyringDiscovery } from "$lib/vault/provider-connection";
import { I18N_KEYS, type I18nKey } from "../../../generated/i18n-keys";

export enum IdentityPlanOutcomeKind {
  /** Every decision ran. */
  Applied = "applied",
  /** A join waits for the fresh key it asks with; the page hands over to
   * that key's ceremony, which asks once the key exists. Decisions after
   * the join have not run. */
  WaitsForKey = "waits-for-key",
  /** Every decision ran, and an identity was added beside the one in use,
   * which stays selected: nothing is set up for the one in use. */
  AddedBeside = "added-beside",
  /** This browser's fresh key exists for a keyring recovered with a
   * passphrase: its words are typed next, and the page connects once they
   * let this browser in. Decisions after it have not run. */
  RecoveryWordsNext = "recovery-words-next",
}

export type IdentityPlanOutcome =
  | { readonly kind: IdentityPlanOutcomeKind.Applied }
  | { readonly kind: IdentityPlanOutcomeKind.AddedBeside }
  | { readonly kind: IdentityPlanOutcomeKind.RecoveryWordsNext }
  | {
      readonly kind: IdentityPlanOutcomeKind.WaitsForKey;
      readonly wait: WaitingIdentityJoin;
    };

export enum IdentityPlanFailureKind {
  Add = "add",
  Join = "join",
  /** No device of the identity approved the request yet. */
  JoinPending = "join-pending",
  /** A device of the identity denied the request. */
  JoinDenied = "join-denied",
  FinishJoin = "finish-join",
  /** The keyring's recovery passphrases could not be read. */
  RecoveryRead = "recovery-read",
  /** Joining with a recovery passphrase did not finish. */
  Recover = "recover",
}

/** A decision that could not run; the plan stops there. */
export class IdentityPlanFailure {
  private static readonly log = browserLogRuntime.createLogger("identity-plan");
  private refusal: OperationFailure | I18nKey | false = false;

  constructor(readonly kind: IdentityPlanFailureKind) {}

  /** The same failure with what refused it, as Rust said it. */
  because(refusal: OperationFailure | I18nKey): IdentityPlanFailure {
    const failure = new IdentityPlanFailure(this.kind);
    failure.refusal = refusal;
    Match.value(refusal).pipe(
      Match.when(Match.instanceOf(OperationFailure), (cause) => {
        const report = cause.report(this.translationKey);
        const warning: Parameters<
          typeof IdentityPlanFailure.log.warnWithContext
        >[0] = {
          message: "identity operation failed",
          serializedContext: JSON.stringify(report),
        };
        IdentityPlanFailure.log.warnWithContext(warning);
      }),
      Match.option,
    );
    return failure;
  }

  /** What failed and, when Rust refused it, why, so the user knows what
   * went wrong instead of only that something did. */
  message(vault: VaultState): string {
    const failed = vault.t(this.translationKey);
    const reason = this.reason();
    if (!reason || reason === this.translationKey) return failed;
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.ProviderIdentitiesFailedBecause,
      replacements: {
        failure: failed,
        reason: vault.t(reason),
      },
    };
    return vault.t(request);
  }

  private reason(): string | false {
    return Match.value(this.refusal).pipe(
      Match.when(
        Match.instanceOfUnsafe(OperationFailure),
        (failure) => failure.report(this.translationKey).messageKey,
      ),
      Match.orElse((key) => key),
    );
  }

  get translationKey(): I18nKey {
    switch (this.kind) {
      case IdentityPlanFailureKind.Add:
        return I18N_KEYS.ProviderIdentitiesAddFailed;
      case IdentityPlanFailureKind.Join:
        return I18N_KEYS.ProviderIdentitiesJoinFailed;
      case IdentityPlanFailureKind.JoinPending:
        return I18N_KEYS.ProviderIdentitiesJoinPending;
      case IdentityPlanFailureKind.JoinDenied:
        return I18N_KEYS.ProviderIdentitiesJoinDenied;
      case IdentityPlanFailureKind.FinishJoin:
        return I18N_KEYS.ProviderIdentitiesFinishJoinFailed;
      case IdentityPlanFailureKind.RecoveryRead:
        return I18N_KEYS.RecoveryPassphraseRecoverLoadFailed;
      case IdentityPlanFailureKind.Recover:
        return I18N_KEYS.RecoveryPassphraseRecoverFailed;
    }
  }
}

/** The vault and lifetime of one identity action. Guided actions supply their
 * route/session guard so late native results cannot affect another selection. */
export type IdentityActionScope = {
  readonly vault: VaultState;
  readonly current: () => boolean;
};

/** Ordinary identity screens use their vault's storage/session checks. */
export function localIdentityAction(vault: VaultState): IdentityActionScope {
  return { vault, current: () => true };
}

/** The decisions to run, and the provider their identities live on. */
export type IdentityPlanRun = {
  readonly guidedDraft?: ProviderDraft;
  readonly source: NookProviderSource;
  readonly planned: readonly PlannedDecision[];
};

/** One call through the session's manager, and what its failure means. */
export type ManagerCall<T> = {
  readonly failure: IdentityPlanFailure;
  readonly run: (manager: NookVaultManager) => Promise<T>;
};

/** Runs identity calls through the session's manager. */
export class IdentityManagerCalls {
  constructor(private readonly scope: IdentityActionScope) {}

  /** Run one call after any queued storage work, so it reads a settled
   * provider. Any refusal is the call's failure, carrying what Rust said. */
  async run<T>(call: ManagerCall<T>): Promise<Result<T, IdentityPlanFailure>> {
    const vault = this.scope.vault;
    const ran = await vault.enqueueStorage<T, IdentityPlanFailure>(async () => {
      if (!this.scope.current()) return err(call.failure);
      const admitted = vault.admitManager();
      if (admitted.isErr()) return err(call.failure.because(admitted.error));
      try {
        const result = await call.run(admitted.value);
        return this.scope.current() ? ok(result) : err(call.failure);
      } catch (refusal) {
        return err(call.failure.because(OperationFailure.caught(refusal)));
      }
    });
    // A queue that refused the call (local data being deleted) is the call's
    // failure; a refusal from Rust keeps its reason.
    return ran.mapErr((failure) =>
      failure instanceof IdentityPlanFailure
        ? failure
        : call.failure.because(failure),
    );
  }
}

/** What a join did with this browser's key. */
export enum IdentityJoinAsked {
  /** The request is in the identity's log at the provider. */
  Requested = "requested",
  /** The fresh key exists: the identity's recovery words are typed next.
   * Nothing was asked of its devices. */
  RecoveryWordsNext = "recovery-words-next",
  /** No key is unlocked here yet. */
  WaitsForDevice = "waits-for-device",
  /** The key in use belongs to an identity; Rust staged a new one. */
  WaitsForNewKey = "waits-for-new-key",
}

/**
 * Asking to join an identity and finishing the join. Every request comes
 * from a fresh, protected key: Rust decides whether the unlocked key is one,
 * or stages a new local identity whose own key ceremony makes one. A join
 * waits on the vault state for that key, so one action is live at a time.
 */
export class IdentityJoinActions {
  constructor(private readonly scope: IdentityActionScope) {}

  /** Ask with the unlocked key when it is fresh; otherwise say which key
   * the join waits for. */
  async ask(
    join: IdentityJoinIntent,
  ): Promise<Result<IdentityJoinAsked, IdentityPlanFailure>> {
    if (!this.scope.vault.deviceProtectionReady)
      return ok(IdentityJoinAsked.WaitsForDevice);
    const call: ManagerCall<IdentityJoinAsked> = {
      failure: new IdentityPlanFailure(IdentityPlanFailureKind.Join),
      run: async (manager) => {
        const start = await manager.begin_identity_join(
          join.identityId,
          join.label,
        );
        if (!this.scope.current()) {
          if (start === "new-key-staged")
            manager.cancel_local_identity_creation();
          throw new IdentityPlanFailure(IdentityPlanFailureKind.Join);
        }
        switch (start) {
          case "current-key":
            await manager.request_identity_join(join.source, join.identityId);
            return IdentityJoinAsked.Requested;
          case "new-key-staged":
            return IdentityJoinAsked.WaitsForNewKey;
        }
      },
    };
    return new IdentityManagerCalls(this.scope).run(call);
  }

  /** Join with a recovery passphrase: when the unlocked key is fresh, the
   * keyring's words are typed next; otherwise say which key the join waits
   * for. Rust checks the words with that key, never before it exists. */
  async recover(
    join: IdentityJoinIntent,
  ): Promise<Result<IdentityJoinAsked, IdentityPlanFailure>> {
    const vault = this.scope.vault;
    if (!vault.deviceProtectionReady)
      return ok(IdentityJoinAsked.WaitsForDevice);
    const call: ManagerCall<IdentityJoinAsked> = {
      failure: new IdentityPlanFailure(IdentityPlanFailureKind.Recover),
      run: async (manager) => {
        const start = await manager.begin_identity_join(
          join.identityId,
          join.label,
        );
        if (!this.scope.current()) {
          if (start === "new-key-staged")
            manager.cancel_local_identity_creation();
          throw new IdentityPlanFailure(IdentityPlanFailureKind.Recover);
        }
        switch (start) {
          case "current-key":
            return IdentityJoinAsked.RecoveryWordsNext;
          case "new-key-staged":
            return IdentityJoinAsked.WaitsForNewKey;
        }
      },
    };
    const ready = await new IdentityManagerCalls(this.scope).run(call);
    if (ready.isOk() && ready.value === IdentityJoinAsked.RecoveryWordsNext)
      vault.keyringRecovery = { kind: KeyringRecoveryKind.Words, join };
    return ready;
  }

  /** Hand the join to the ceremony of the key it waits for. */
  waitFor(wait: WaitingIdentityJoin): void {
    const vault = this.scope.vault;
    vault.identityJoin = wait;
    switch (wait.kind) {
      case IdentityJoinWaitKind.Device:
        return;
      case IdentityJoinWaitKind.NewKey:
        vault.newIdentityName = wait.join.label;
        vault.newIdentity = NewIdentityStage.Key;
    }
  }

  /** The key the join waited for exists now: ask with it, or type the
   * recovery words next. A key that still cannot join stops the join
   * instead of starting another ceremony. */
  async resume(
    wait: WaitingIdentityJoin,
  ): Promise<Result<IdentityJoinAsked, IdentityPlanFailure>> {
    this.scope.vault.identityJoin = { kind: IdentityJoinWaitKind.Idle };
    const staged = await this.restage(wait);
    if (staged.isErr()) return err(staged.error);
    const asked = await this.joinFor(wait);
    if (asked.isErr()) return asked;
    switch (asked.value) {
      case IdentityJoinAsked.Requested:
        this.announce();
        return asked;
      case IdentityJoinAsked.RecoveryWordsNext:
        return asked;
      case IdentityJoinAsked.WaitsForNewKey:
        if (wait.kind === IdentityJoinWaitKind.Device) {
          const next: WaitingIdentityJoin = {
            kind: IdentityJoinWaitKind.NewKey,
            join: wait.join,
            purpose: wait.purpose,
          };
          this.waitFor(next);
          return asked;
        }
        this.cancelStagedKey();
        return err(new IdentityPlanFailure(IdentityPlanFailureKind.Join));
      case IdentityJoinAsked.WaitsForDevice:
        return err(new IdentityPlanFailure(IdentityPlanFailureKind.Join));
    }
  }

  /** Making the key started this browser's own session, which drops the
   * provider the page staged: a join read through the staged provider
   * stages it again first. One the page names opens itself. */
  private async restage(
    wait: WaitingIdentityJoin,
  ): Promise<Result<true, IdentityPlanFailure>> {
    switch (wait.join.source.kind) {
      case "remote":
        return ok(true);
      case "currentProvider":
        break;
    }
    const failure = new IdentityPlanFailure(
      wait.purpose === IdentityJoinPurpose.Ask
        ? IdentityPlanFailureKind.Join
        : IdentityPlanFailureKind.Recover,
    );
    const staged = await this.scope.vault.discoverStagedKeyrings();
    if (staged.isErr()) return err(failure.because(staged.error));
    // Nothing staged again means the provider is gone: the join cannot be
    // asked there, so it stops and says so.
    switch (staged.value) {
      case StagedKeyringDiscovery.Listed:
        return ok(true);
      case StagedKeyringDiscovery.NotFound:
        return err(failure.because(I18N_KEYS.AuthStorageKeyringNotFound));
    }
  }

  /** What the waiting join does with its key. */
  private joinFor(
    wait: WaitingIdentityJoin,
  ): Promise<Result<IdentityJoinAsked, IdentityPlanFailure>> {
    switch (wait.purpose) {
      case IdentityJoinPurpose.Ask:
        return this.ask(wait.join);
      case IdentityJoinPurpose.Recover:
        return this.recover(wait.join);
    }
  }

  /** Leave a waiting join; a new identity staged for it goes too. */
  cancel(): void {
    const wait = this.scope.vault.identityJoin;
    this.scope.vault.identityJoin = { kind: IdentityJoinWaitKind.Idle };
    switch (wait.kind) {
      case IdentityJoinWaitKind.Idle:
      case IdentityJoinWaitKind.Device:
        return;
      case IdentityJoinWaitKind.NewKey:
        this.cancelStagedKey();
    }
  }

  private cancelStagedKey(): void {
    const manager = this.scope.vault.admitManager();
    if (manager.isOk()) manager.value.cancel_local_identity_creation();
  }

  announce(): void {
    this.scope.vault.showSuccess(
      this.scope.vault.t(I18N_KEYS.AccessCheckJoinRequested),
    );
  }

  /** Finish a join a device approved: Rust adds the identity under its
   * original id, then the page follows it as after an invite join. */
  async admit(
    join: IdentityJoinIntent,
  ): Promise<Result<IdentityPlanOutcomeKind, IdentityPlanFailure>> {
    const call: ManagerCall<NookIdentityJoinCompletion["state"]> = {
      failure: new IdentityPlanFailure(IdentityPlanFailureKind.FinishJoin),
      run: async (manager) =>
        (await manager.complete_identity_join(join.source, join.identityId))
          .state,
    };
    const completed = await new IdentityManagerCalls(this.scope).run(call);
    if (completed.isErr()) return err(completed.error);
    switch (completed.value) {
      case "pending":
        return err(
          new IdentityPlanFailure(IdentityPlanFailureKind.JoinPending),
        );
      case "denied":
        return err(new IdentityPlanFailure(IdentityPlanFailureKind.JoinDenied));
      case "approved":
        break;
    }
    return ok(IdentityPlanOutcomeKind.Applied);
  }

  async finish(
    join: IdentityJoinIntent,
  ): Promise<Result<IdentityPlanOutcomeKind, IdentityPlanFailure>> {
    const admitted = await this.admit(join);
    if (admitted.isErr()) return admitted;
    const vault = this.scope.vault;
    await new IdentityDirectoryLoader(vault).reload();
    if (!this.scope.current())
      return err(new IdentityPlanFailure(IdentityPlanFailureKind.FinishJoin));
    const followed = await vault.identityControl.followInviteJoin(join.label);
    if (followed.isErr())
      vault.errorMsg = vault.t(followed.error.translationKey);
    return ok(IdentityPlanOutcomeKind.Applied);
  }
}

/**
 * Runs an identity plan, one decision at a time, in listing order. Rust
 * proves each one (a passkey tap for adding or merging, a fresh key for
 * joining) and fails closed; the first failure stops the plan.
 */
export class IdentityPlanActions {
  constructor(private readonly scope: IdentityActionScope) {}

  async run({
    source,
    planned,
    guidedDraft,
  }: IdentityPlanRun): Promise<
    Result<IdentityPlanOutcome, IdentityPlanFailure>
  > {
    const names = new IdentityDecisionText(this.scope.vault);
    let outcome: IdentityPlanOutcome = {
      kind: IdentityPlanOutcomeKind.Applied,
    };
    for (const { choice, decision } of planned) {
      const join: IdentityJoinIntent = {
        ...(guidedDraft ? { guidedDraft } : {}),
        source,
        identityId: choice.identity.identityId,
        label: names.name(choice),
      };
      const step: PlanStep = { decision, join, standing: choice.standing };
      const ran = await this.step(step);
      if (ran.isErr()) return err(ran.error);
      switch (ran.value.kind) {
        case IdentityPlanOutcomeKind.Applied:
          continue;
        case IdentityPlanOutcomeKind.AddedBeside:
          outcome = ran.value;
          continue;
        case IdentityPlanOutcomeKind.WaitsForKey:
        case IdentityPlanOutcomeKind.RecoveryWordsNext:
          return ran;
      }
    }
    return ok(outcome);
  }

  /** Run one decision for one identity. */
  private async step({
    decision,
    join,
    standing,
  }: PlanStep): Promise<Result<IdentityPlanOutcome, IdentityPlanFailure>> {
    const applied: IdentityPlanOutcome = {
      kind: IdentityPlanOutcomeKind.Applied,
    };
    const calls = new IdentityManagerCalls(this.scope);
    const joins = new IdentityJoinActions(this.scope);
    switch (decision) {
      case "addToBrowser": {
        const add: ManagerCall<IdentityPlanOutcome> = {
          failure: new IdentityPlanFailure(IdentityPlanFailureKind.Add),
          run: async (manager) => {
            const added =
              standing.kind === "openedByPasskey"
                ? await manager.open_keyring_with_checked_passkey(
                    join.source,
                    join.identityId,
                  )
                : await manager.add_identity_with_passkey(
                    join.source,
                    join.identityId,
                    location.hostname,
                  );
            if (added.selection === "inUse" && this.scope.current()) {
              this.scope.vault.deviceId = manager.device_id;
              this.scope.vault.devicePublicKey = manager.device_public_key;
              this.scope.vault.deviceProtectionLockedStatus =
                DeviceProtectionStatus.Passkey;
              this.scope.vault.deviceProtectionStatus =
                await manager.device_protection_status();
              this.scope.vault.sessionExpiredByIdle = false;
            }
            return IdentityPlanActions.added(added.selection);
          },
        };
        return calls.run(add);
      }
      case "addWithPasskeyInUse": {
        // The passkey in use here protects a new key for the identity, which
        // its member key adds: one tap, nothing to create, no device asked.
        const add: ManagerCall<IdentityPlanOutcome> = {
          failure: new IdentityPlanFailure(IdentityPlanFailureKind.Add),
          run: async (manager) => {
            const added = await manager.add_identity_with_passkey_in_use(
              join.source,
              join.identityId,
              location.hostname,
            );
            return IdentityPlanActions.added(added.selection);
          },
        };
        const added = await calls.run(add);
        if (added.isOk())
          await new IdentityDirectoryLoader(this.scope.vault).reload();
        return added;
      }
      case "askToJoin": {
        const asked = await joins.ask(join);
        if (asked.isErr()) return err(asked.error);
        const waiting: AskedJoin = {
          asked: asked.value,
          join,
          purpose: IdentityJoinPurpose.Ask,
        };
        const outcome = this.waiting(waiting);
        switch (outcome.kind) {
          case IdentityPlanOutcomeKind.Applied:
            joins.announce();
            break;
          case IdentityPlanOutcomeKind.RecoveryWordsNext:
            break;
          case IdentityPlanOutcomeKind.WaitsForKey:
            joins.waitFor(outcome.wait);
        }
        return ok(outcome);
      }
      case "recoverWithPassphrase": {
        const ready = await joins.recover(join);
        if (ready.isErr()) return err(ready.error);
        const waiting: AskedJoin = {
          asked: ready.value,
          join,
          purpose: IdentityJoinPurpose.Recover,
        };
        const outcome = this.waiting(waiting);
        switch (outcome.kind) {
          case IdentityPlanOutcomeKind.Applied:
          case IdentityPlanOutcomeKind.RecoveryWordsNext:
            break;
          case IdentityPlanOutcomeKind.WaitsForKey:
            joins.waitFor(outcome.wait);
        }
        return ok(outcome);
      }
      case "finishJoining":
        return (await joins.finish(join)).map(() => applied);
    }
  }

  /** Where Rust put an identity it added: in use when none was, otherwise
   * beside the one in use. */
  private static added(selection: AddedIdentitySelection): IdentityPlanOutcome {
    switch (selection) {
      case "inUse":
        return { kind: IdentityPlanOutcomeKind.Applied };
      case "besideIdentityInUse":
        return { kind: IdentityPlanOutcomeKind.AddedBeside };
    }
  }

  /** Whether a join waits for a key, and which. */
  private waiting({ asked, join, purpose }: AskedJoin): AskedJoinOutcome {
    switch (asked) {
      case IdentityJoinAsked.Requested:
        return { kind: IdentityPlanOutcomeKind.Applied };
      case IdentityJoinAsked.RecoveryWordsNext:
        return { kind: IdentityPlanOutcomeKind.RecoveryWordsNext };
      case IdentityJoinAsked.WaitsForDevice:
        return {
          kind: IdentityPlanOutcomeKind.WaitsForKey,
          wait: { kind: IdentityJoinWaitKind.Device, join, purpose },
        };
      case IdentityJoinAsked.WaitsForNewKey:
        return {
          kind: IdentityPlanOutcomeKind.WaitsForKey,
          wait: { kind: IdentityJoinWaitKind.NewKey, join, purpose },
        };
    }
  }
}

/** One decision of a plan, for the identity it names. */
type PlanStep = {
  readonly standing: PlannedDecision["choice"]["standing"];
  readonly decision: PlannedDecision["decision"];
  readonly join: IdentityJoinIntent;
};

/** What asking to join leaves: it adds no identity by itself. */
type AskedJoinOutcome = Exclude<
  IdentityPlanOutcome,
  { readonly kind: IdentityPlanOutcomeKind.AddedBeside }
>;

/** How Rust answered asking to join, for the identity asked. */
type AskedJoin = {
  readonly asked: IdentityJoinAsked;
  readonly join: IdentityJoinIntent;
  readonly purpose: IdentityJoinPurpose;
};
