import { Match } from "effect";
import { browserLogRuntime } from "$lib/runtime/log";
import { OperationFailure } from "$lib/runtime/storage-failure";
import { err, ok, type Result } from "neverthrow";
import {
  DeviceProtectionStatus,
  type AddedKeyringSelection,
  type NookKeyringJoinCompletion,
  type ProviderDraft,
  type NookProviderSource,
  type NookVaultManager,
} from "$app-wasm";
import {
  KeyringDecisionText,
  type PlannedDecision,
} from "$lib/components/provider-vaults/keyring-plan.svelte";
import { KeyringDirectoryLoader } from "$lib/components/keyrings/keyring-directory-loader.svelte";
import type { VaultState } from "$lib/vault.svelte";
import {
  KeyringJoinPurpose,
  KeyringJoinWaitKind,
  KeyringRecoveryKind,
  type KeyringJoinIntent,
  type WaitingKeyringJoin,
} from "$lib/vault/keyring-join-wait";
import { NewKeyringStage } from "$lib/vault/state/ui.svelte";
import { StagedKeyringDiscovery } from "$lib/vault/provider-connection";
import { I18N_KEYS, type I18nKey } from "../../../generated/i18n-keys";

export enum KeyringPlanOutcomeKind {
  /** Every decision ran. */
  Applied = "applied",
  /** A join waits for the fresh key it asks with; the page hands over to
   * that key's ceremony, which asks once the key exists. Decisions after
   * the join have not run. */
  WaitsForKey = "waits-for-key",
  /** Every decision ran, and a keyring was added beside the one in use,
   * which stays selected: nothing is set up for the one in use. */
  AddedBeside = "added-beside",
  /** This browser's fresh key exists for a keyring recovered with a
   * passphrase: its words are typed next, and the page connects once they
   * let this browser in. Decisions after it have not run. */
  RecoveryWordsNext = "recovery-words-next",
}

export type KeyringPlanOutcome =
  | { readonly kind: KeyringPlanOutcomeKind.Applied }
  | { readonly kind: KeyringPlanOutcomeKind.AddedBeside }
  | { readonly kind: KeyringPlanOutcomeKind.RecoveryWordsNext }
  | {
      readonly kind: KeyringPlanOutcomeKind.WaitsForKey;
      readonly wait: WaitingKeyringJoin;
    };

export enum KeyringPlanFailureKind {
  Add = "add",
  Join = "join",
  /** No device of the keyring approved the request yet. */
  JoinPending = "join-pending",
  /** A device of the keyring denied the request. */
  JoinDenied = "join-denied",
  FinishJoin = "finish-join",
  /** The keyring's recovery passphrases could not be read. */
  RecoveryRead = "recovery-read",
  /** Joining with a recovery passphrase did not finish. */
  Recover = "recover",
}

/** A decision that could not run; the plan stops there. */
export class KeyringPlanFailure {
  private static readonly log = browserLogRuntime.createLogger("keyring-plan");
  private refusal: OperationFailure | I18nKey | false = false;

  constructor(readonly kind: KeyringPlanFailureKind) {}

  /** The same failure with what refused it, as Rust said it. */
  because(refusal: OperationFailure | I18nKey): KeyringPlanFailure {
    const failure = new KeyringPlanFailure(this.kind);
    failure.refusal = refusal;
    Match.value(refusal).pipe(
      Match.when(Match.instanceOf(OperationFailure), (cause) => {
        const report = cause.report(this.translationKey);
        const warning: Parameters<
          typeof KeyringPlanFailure.log.warnWithContext
        >[0] = {
          message: "keyring operation failed",
          serializedContext: JSON.stringify(report),
        };
        KeyringPlanFailure.log.warnWithContext(warning);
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
      case KeyringPlanFailureKind.Add:
        return I18N_KEYS.ProviderIdentitiesAddFailed;
      case KeyringPlanFailureKind.Join:
        return I18N_KEYS.ProviderIdentitiesJoinFailed;
      case KeyringPlanFailureKind.JoinPending:
        return I18N_KEYS.ProviderIdentitiesJoinPending;
      case KeyringPlanFailureKind.JoinDenied:
        return I18N_KEYS.ProviderIdentitiesJoinDenied;
      case KeyringPlanFailureKind.FinishJoin:
        return I18N_KEYS.ProviderIdentitiesFinishJoinFailed;
      case KeyringPlanFailureKind.RecoveryRead:
        return I18N_KEYS.RecoveryPassphraseRecoverLoadFailed;
      case KeyringPlanFailureKind.Recover:
        return I18N_KEYS.RecoveryPassphraseRecoverFailed;
    }
  }
}

/** The vault and lifetime of one keyring action. Guided actions supply their
 * route/session guard so late native results cannot affect another selection. */
export type KeyringActionScope = {
  readonly vault: VaultState;
  readonly current: () => boolean;
};

/** Ordinary keyring screens use their vault's storage/session checks. */
export function localKeyringAction(vault: VaultState): KeyringActionScope {
  return { vault, current: () => true };
}

/** The decisions to run, and the provider their keyrings live on. */
export type KeyringPlanRun = {
  readonly guidedDraft?: ProviderDraft;
  readonly source: NookProviderSource;
  readonly planned: readonly PlannedDecision[];
};

/** One call through the session's manager, and what its failure means. */
export type ManagerCall<T> = {
  readonly failure: KeyringPlanFailure;
  readonly run: (manager: NookVaultManager) => Promise<T>;
};

/** Runs keyring calls through the session's manager. */
export class KeyringManagerCalls {
  constructor(private readonly scope: KeyringActionScope) {}

  /** Run one call after any queued storage work, so it reads a settled
   * provider. Any refusal is the call's failure, carrying what Rust said. */
  async run<T>(call: ManagerCall<T>): Promise<Result<T, KeyringPlanFailure>> {
    const vault = this.scope.vault;
    const ran = await vault.enqueueStorage<T, KeyringPlanFailure>(async () => {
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
      failure instanceof KeyringPlanFailure
        ? failure
        : call.failure.because(failure),
    );
  }
}

/** What a join did with this browser's key. */
export enum KeyringJoinAsked {
  /** The request is in the keyring's log at the provider. */
  Requested = "requested",
  /** The fresh key exists: the keyring's recovery words are typed next.
   * Nothing was asked of its devices. */
  RecoveryWordsNext = "recovery-words-next",
  /** No key is unlocked here yet. */
  WaitsForDevice = "waits-for-device",
  /** The key in use belongs to a keyring; Rust staged a new one. */
  WaitsForNewKey = "waits-for-new-key",
}

/**
 * Asking to join a keyring and finishing the join. Every request comes
 * from a fresh, protected key: Rust decides whether the unlocked key is one,
 * or stages a new local keyring whose own key ceremony makes one. A join
 * waits on the vault state for that key, so one action is live at a time.
 */
export class KeyringJoinActions {
  constructor(private readonly scope: KeyringActionScope) {}

  /** Ask with the unlocked key when it is fresh; otherwise say which key
   * the join waits for. */
  async ask(
    join: KeyringJoinIntent,
  ): Promise<Result<KeyringJoinAsked, KeyringPlanFailure>> {
    if (!this.scope.vault.deviceProtectionReady)
      return ok(KeyringJoinAsked.WaitsForDevice);
    const call: ManagerCall<KeyringJoinAsked> = {
      failure: new KeyringPlanFailure(KeyringPlanFailureKind.Join),
      run: async (manager) => {
        const start = await manager.begin_keyring_join(
          join.keyringId,
          join.label,
        );
        if (!this.scope.current()) {
          if (start === "new-key-staged")
            manager.cancel_local_keyring_creation();
          throw new KeyringPlanFailure(KeyringPlanFailureKind.Join);
        }
        switch (start) {
          case "current-key":
            await manager.request_keyring_join(join.source, join.keyringId);
            return KeyringJoinAsked.Requested;
          case "new-key-staged":
            return KeyringJoinAsked.WaitsForNewKey;
        }
      },
    };
    return new KeyringManagerCalls(this.scope).run(call);
  }

  /** Join with a recovery passphrase: when the unlocked key is fresh, the
   * keyring's words are typed next; otherwise say which key the join waits
   * for. Rust checks the words with that key, never before it exists. */
  async recover(
    join: KeyringJoinIntent,
  ): Promise<Result<KeyringJoinAsked, KeyringPlanFailure>> {
    const vault = this.scope.vault;
    if (!vault.deviceProtectionReady)
      return ok(KeyringJoinAsked.WaitsForDevice);
    const call: ManagerCall<KeyringJoinAsked> = {
      failure: new KeyringPlanFailure(KeyringPlanFailureKind.Recover),
      run: async (manager) => {
        const start = await manager.begin_keyring_join(
          join.keyringId,
          join.label,
        );
        if (!this.scope.current()) {
          if (start === "new-key-staged")
            manager.cancel_local_keyring_creation();
          throw new KeyringPlanFailure(KeyringPlanFailureKind.Recover);
        }
        switch (start) {
          case "current-key":
            return KeyringJoinAsked.RecoveryWordsNext;
          case "new-key-staged":
            return KeyringJoinAsked.WaitsForNewKey;
        }
      },
    };
    const ready = await new KeyringManagerCalls(this.scope).run(call);
    if (ready.isOk() && ready.value === KeyringJoinAsked.RecoveryWordsNext)
      vault.keyringRecovery = { kind: KeyringRecoveryKind.Words, join };
    return ready;
  }

  /** Hand the join to the ceremony of the key it waits for. */
  waitFor(wait: WaitingKeyringJoin): void {
    const vault = this.scope.vault;
    vault.keyringJoin = wait;
    switch (wait.kind) {
      case KeyringJoinWaitKind.Device:
        return;
      case KeyringJoinWaitKind.NewKey:
        vault.newKeyringName = wait.join.label;
        vault.newKeyring = NewKeyringStage.Key;
    }
  }

  /** The key the join waited for exists now: ask with it, or type the
   * recovery words next. A key that still cannot join stops the join
   * instead of starting another ceremony. */
  async resume(
    wait: WaitingKeyringJoin,
  ): Promise<Result<KeyringJoinAsked, KeyringPlanFailure>> {
    this.scope.vault.keyringJoin = { kind: KeyringJoinWaitKind.Idle };
    const staged = await this.restage(wait);
    if (staged.isErr()) return err(staged.error);
    const asked = await this.joinFor(wait);
    if (asked.isErr()) return asked;
    switch (asked.value) {
      case KeyringJoinAsked.Requested:
        this.announce();
        return asked;
      case KeyringJoinAsked.RecoveryWordsNext:
        return asked;
      case KeyringJoinAsked.WaitsForNewKey:
        if (wait.kind === KeyringJoinWaitKind.Device) {
          const next: WaitingKeyringJoin = {
            kind: KeyringJoinWaitKind.NewKey,
            join: wait.join,
            purpose: wait.purpose,
          };
          this.waitFor(next);
          return asked;
        }
        this.cancelStagedKey();
        return err(new KeyringPlanFailure(KeyringPlanFailureKind.Join));
      case KeyringJoinAsked.WaitsForDevice:
        return err(new KeyringPlanFailure(KeyringPlanFailureKind.Join));
    }
  }

  /** Making the key started this browser's own session, which drops the
   * provider the page staged: a join read through the staged provider
   * stages it again first. One the page names opens itself. */
  private async restage(
    wait: WaitingKeyringJoin,
  ): Promise<Result<true, KeyringPlanFailure>> {
    switch (wait.join.source.kind) {
      case "remote":
        return ok(true);
      case "currentProvider":
        break;
    }
    const failure = new KeyringPlanFailure(
      wait.purpose === KeyringJoinPurpose.Ask
        ? KeyringPlanFailureKind.Join
        : KeyringPlanFailureKind.Recover,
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
    wait: WaitingKeyringJoin,
  ): Promise<Result<KeyringJoinAsked, KeyringPlanFailure>> {
    switch (wait.purpose) {
      case KeyringJoinPurpose.Ask:
        return this.ask(wait.join);
      case KeyringJoinPurpose.Recover:
        return this.recover(wait.join);
    }
  }

  /** Leave a waiting join; a new keyring staged for it goes too. */
  cancel(): void {
    const wait = this.scope.vault.keyringJoin;
    this.scope.vault.keyringJoin = { kind: KeyringJoinWaitKind.Idle };
    switch (wait.kind) {
      case KeyringJoinWaitKind.Idle:
      case KeyringJoinWaitKind.Device:
        return;
      case KeyringJoinWaitKind.NewKey:
        this.cancelStagedKey();
    }
  }

  private cancelStagedKey(): void {
    const manager = this.scope.vault.admitManager();
    if (manager.isOk()) manager.value.cancel_local_keyring_creation();
  }

  announce(): void {
    this.scope.vault.showSuccess(
      this.scope.vault.t(I18N_KEYS.AccessCheckJoinRequested),
    );
  }

  /** Finish a join a device approved: Rust adds the keyring under its
   * original id, then the page follows it as after an invite join. */
  async admit(
    join: KeyringJoinIntent,
  ): Promise<Result<KeyringPlanOutcomeKind, KeyringPlanFailure>> {
    const call: ManagerCall<NookKeyringJoinCompletion["state"]> = {
      failure: new KeyringPlanFailure(KeyringPlanFailureKind.FinishJoin),
      run: async (manager) =>
        (await manager.complete_keyring_join(join.source, join.keyringId))
          .state,
    };
    const completed = await new KeyringManagerCalls(this.scope).run(call);
    if (completed.isErr()) return err(completed.error);
    switch (completed.value) {
      case "pending":
        return err(
          new KeyringPlanFailure(KeyringPlanFailureKind.JoinPending),
        );
      case "denied":
        return err(new KeyringPlanFailure(KeyringPlanFailureKind.JoinDenied));
      case "approved":
        break;
    }
    return ok(KeyringPlanOutcomeKind.Applied);
  }

  async finish(
    join: KeyringJoinIntent,
  ): Promise<Result<KeyringPlanOutcomeKind, KeyringPlanFailure>> {
    const admitted = await this.admit(join);
    if (admitted.isErr()) return admitted;
    const vault = this.scope.vault;
    await new KeyringDirectoryLoader(vault).reload();
    if (!this.scope.current())
      return err(new KeyringPlanFailure(KeyringPlanFailureKind.FinishJoin));
    const followed = await vault.keyringControl.followInviteJoin(join.label);
    if (followed.isErr())
      vault.errorMsg = vault.t(followed.error.translationKey);
    return ok(KeyringPlanOutcomeKind.Applied);
  }
}

/**
 * Runs a keyring plan, one decision at a time, in listing order. Rust
 * proves each one (a passkey tap for adding or merging, a fresh key for
 * joining) and fails closed; the first failure stops the plan.
 */
export class KeyringPlanActions {
  constructor(private readonly scope: KeyringActionScope) {}

  async run({
    source,
    planned,
    guidedDraft,
  }: KeyringPlanRun): Promise<
    Result<KeyringPlanOutcome, KeyringPlanFailure>
  > {
    const names = new KeyringDecisionText(this.scope.vault);
    let outcome: KeyringPlanOutcome = {
      kind: KeyringPlanOutcomeKind.Applied,
    };
    for (const { choice, decision } of planned) {
      const join: KeyringJoinIntent = {
        ...(guidedDraft ? { guidedDraft } : {}),
        source,
        keyringId: choice.keyring.keyringId,
        label: names.name(choice),
      };
      const step: PlanStep = { decision, join, standing: choice.standing };
      const ran = await this.step(step);
      if (ran.isErr()) return err(ran.error);
      switch (ran.value.kind) {
        case KeyringPlanOutcomeKind.Applied:
          continue;
        case KeyringPlanOutcomeKind.AddedBeside:
          outcome = ran.value;
          continue;
        case KeyringPlanOutcomeKind.WaitsForKey:
        case KeyringPlanOutcomeKind.RecoveryWordsNext:
          return ran;
      }
    }
    return ok(outcome);
  }

  /** Run one decision for one keyring. */
  private async step({
    decision,
    join,
    standing,
  }: PlanStep): Promise<Result<KeyringPlanOutcome, KeyringPlanFailure>> {
    const applied: KeyringPlanOutcome = {
      kind: KeyringPlanOutcomeKind.Applied,
    };
    const calls = new KeyringManagerCalls(this.scope);
    const joins = new KeyringJoinActions(this.scope);
    switch (decision) {
      case "addToBrowser": {
        const add: ManagerCall<KeyringPlanOutcome> = {
          failure: new KeyringPlanFailure(KeyringPlanFailureKind.Add),
          run: async (manager) => {
            const added =
              standing.kind === "openedByPasskey"
                ? await manager.open_keyring_with_checked_passkey(
                    join.source,
                    join.keyringId,
                  )
                : await manager.add_keyring_with_passkey(
                    join.source,
                    join.keyringId,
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
            return KeyringPlanActions.added(added.selection);
          },
        };
        return calls.run(add);
      }
      case "addWithPasskeyInUse": {
        // The passkey in use here protects a new key for the keyring, which
        // its member key adds: one tap, nothing to create, no device asked.
        const add: ManagerCall<KeyringPlanOutcome> = {
          failure: new KeyringPlanFailure(KeyringPlanFailureKind.Add),
          run: async (manager) => {
            const added = await manager.add_keyring_with_passkey_in_use(
              join.source,
              join.keyringId,
              location.hostname,
            );
            return KeyringPlanActions.added(added.selection);
          },
        };
        const added = await calls.run(add);
        if (added.isOk())
          await new KeyringDirectoryLoader(this.scope.vault).reload();
        return added;
      }
      case "askToJoin": {
        const asked = await joins.ask(join);
        if (asked.isErr()) return err(asked.error);
        const waiting: AskedJoin = {
          asked: asked.value,
          join,
          purpose: KeyringJoinPurpose.Ask,
        };
        const outcome = this.waiting(waiting);
        switch (outcome.kind) {
          case KeyringPlanOutcomeKind.Applied:
            joins.announce();
            break;
          case KeyringPlanOutcomeKind.RecoveryWordsNext:
            break;
          case KeyringPlanOutcomeKind.WaitsForKey:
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
          purpose: KeyringJoinPurpose.Recover,
        };
        const outcome = this.waiting(waiting);
        switch (outcome.kind) {
          case KeyringPlanOutcomeKind.Applied:
          case KeyringPlanOutcomeKind.RecoveryWordsNext:
            break;
          case KeyringPlanOutcomeKind.WaitsForKey:
            joins.waitFor(outcome.wait);
        }
        return ok(outcome);
      }
      case "finishJoining":
        return (await joins.finish(join)).map(() => applied);
    }
  }

  /** Where Rust put a keyring it added: in use when none was, otherwise
   * beside the one in use. */
  private static added(selection: AddedKeyringSelection): KeyringPlanOutcome {
    switch (selection) {
      case "inUse":
        return { kind: KeyringPlanOutcomeKind.Applied };
      case "besideKeyringInUse":
        return { kind: KeyringPlanOutcomeKind.AddedBeside };
    }
  }

  /** Whether a join waits for a key, and which. */
  private waiting({ asked, join, purpose }: AskedJoin): AskedJoinOutcome {
    switch (asked) {
      case KeyringJoinAsked.Requested:
        return { kind: KeyringPlanOutcomeKind.Applied };
      case KeyringJoinAsked.RecoveryWordsNext:
        return { kind: KeyringPlanOutcomeKind.RecoveryWordsNext };
      case KeyringJoinAsked.WaitsForDevice:
        return {
          kind: KeyringPlanOutcomeKind.WaitsForKey,
          wait: { kind: KeyringJoinWaitKind.Device, join, purpose },
        };
      case KeyringJoinAsked.WaitsForNewKey:
        return {
          kind: KeyringPlanOutcomeKind.WaitsForKey,
          wait: { kind: KeyringJoinWaitKind.NewKey, join, purpose },
        };
    }
  }
}

/** One decision of a plan, for the keyring it names. */
type PlanStep = {
  readonly standing: PlannedDecision["choice"]["standing"];
  readonly decision: PlannedDecision["decision"];
  readonly join: KeyringJoinIntent;
};

/** What asking to join leaves: it adds no keyring by itself. */
type AskedJoinOutcome = Exclude<
  KeyringPlanOutcome,
  { readonly kind: KeyringPlanOutcomeKind.AddedBeside }
>;

/** How Rust answered asking to join, for the keyring asked. */
type AskedJoin = {
  readonly asked: KeyringJoinAsked;
  readonly join: KeyringJoinIntent;
  readonly purpose: KeyringJoinPurpose;
};
