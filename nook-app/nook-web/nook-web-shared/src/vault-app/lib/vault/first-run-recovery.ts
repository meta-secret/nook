import { err, ok, type Result } from "neverthrow";
import type {
  IdentityRecoveryPassphraseView,
  NookRecoveryWordsCheck,
} from "$app-wasm";
import { IdentityDirectoryLoader } from "$lib/components/identities/identity-directory-loader.svelte";
import {
  FirstRunJoinKind,
  KeyringRecoveryKind,
  type IdentityJoinIntent,
} from "$lib/vault/identity-join-wait";
import {
  IdentityManagerCalls,
  IdentityPlanFailure,
  IdentityPlanFailureKind,
  type ManagerCall,
  type IdentityActionScope,
} from "$lib/vault/identity-plan-actions";
import {
  RecoveryWordsOutcomeKind,
  recoveryWordsOutcome,
  type RecoveryWordsOutcome,
} from "$lib/vault/recovery-words";
import { I18N_KEYS } from "../../../generated/i18n-keys";

/** Named values required by `FirstRunRecovery.recover`. */
export type FirstRunRecoveryAttempt = {
  readonly join: IdentityJoinIntent;
  /** The recovery passphrase picked by its label. */
  readonly recoveryId: string;
  readonly words: string;
  /** Connects the keyring's sync provider once this browser is in it;
   * true when it connected. */
  readonly connect: () => Promise<boolean>;
};

/** The keyring joined with the words, and how its page connects it. */
type RecoveryJoin = Pick<FirstRunRecoveryAttempt, "join" | "connect">;

enum RecoveryKeyKind {
  /** This browser's fresh key asks: Rust checked the words with it. */
  Checked = "checked",
  /** The key in use belongs to a keyring: setup recovers only with a
   * fresh one. */
  InUse = "in-use",
}

type RecoveryKey =
  | {
      readonly kind: RecoveryKeyKind.Checked;
      readonly check: NookRecoveryWordsCheck;
    }
  | { readonly kind: RecoveryKeyKind.InUse };

/**
 * Joining a keyring on a sync provider with one of its recovery
 * passphrases, in first-run setup or from a list of keyrings. This
 * browser's fresh key exists already, so Rust chooses that key, unseals
 * the recovery key with the typed words, and approves it; the join then
 * finishes as an approved request does, and the page connects the
 * provider its own way. Words Rust refuses come back for the form; nothing
 * is written for them.
 */
export class FirstRunRecovery {
  constructor(private readonly scope: IdentityActionScope) {}

  /** The keyring's recovery passphrases, by label, from its log at the
   * provider. */
  async passphrases(
    join: IdentityJoinIntent,
  ): Promise<
    Result<readonly IdentityRecoveryPassphraseView[], IdentityPlanFailure>
  > {
    const call: ManagerCall<readonly IdentityRecoveryPassphraseView[]> = {
      failure: new IdentityPlanFailure(IdentityPlanFailureKind.RecoveryRead),
      run: async (manager) =>
        (
          await manager.recovery_passphrases_at_source(
            join.source,
            join.identityId,
          )
        ).passphrases,
    };
    return new IdentityManagerCalls(this.scope).run(call);
  }

  /** Join with the typed words. Accepted, the keyring is set up here and
   * its provider connected, as after an approved join. */
  async recover({
    join,
    recoveryId,
    words,
    connect,
  }: FirstRunRecoveryAttempt): Promise<
    Result<RecoveryWordsOutcome, IdentityPlanFailure>
  > {
    const vault = this.scope.vault;
    const failure = new IdentityPlanFailure(IdentityPlanFailureKind.Recover);
    if (!vault.deviceProtectionReady)
      return err(failure.because(I18N_KEYS.ErrorsIdentityJoinPasskeyLocked));
    const call: ManagerCall<RecoveryKey> = {
      failure,
      run: async (manager) => {
        const start = await manager.begin_identity_join(
          join.identityId,
          join.label,
        );
        switch (start) {
          case "current-key":
            if (!this.scope.current()) throw failure;
            return {
              kind: RecoveryKeyKind.Checked,
              check: await manager.recover_identity_with_passphrase(
                join.source,
                join.identityId,
                recoveryId,
                words,
              ),
            };
          case "new-key-staged":
            manager.cancel_local_identity_creation();
            return { kind: RecoveryKeyKind.InUse };
        }
      },
    };
    const ran = await new IdentityManagerCalls(this.scope).run(call);
    if (ran.isErr()) return err(ran.error);
    switch (ran.value.kind) {
      case RecoveryKeyKind.InUse:
        return err(failure.because(I18N_KEYS.ErrorsIdentityJoinPasskeyInUse));
      case RecoveryKeyKind.Checked: {
        const joined: RecoveryJoin = { join, connect };
        return this.followed(joined, recoveryWordsOutcome(ran.value.check));
      }
    }
  }

  /** After accepted words: load the keyring as after an approved join,
   * then connect its provider. This browser is in the keyring either way;
   * a load that failed stays said, and a recovery that did not finish is
   * not announced. */
  private async followed(
    ...[{ join, connect }, outcome]: readonly [
      RecoveryJoin,
      RecoveryWordsOutcome,
    ]
  ): Promise<Result<RecoveryWordsOutcome, IdentityPlanFailure>> {
    switch (outcome.kind) {
      case RecoveryWordsOutcomeKind.Refused:
        return ok(outcome);
      case RecoveryWordsOutcomeKind.Accepted:
        break;
    }
    const vault = this.scope.vault;
    if (join.guidedDraft && vault.guidedKeyringJoin) {
      await connect();
      return ok(outcome);
    }
    await new IdentityDirectoryLoader(vault).reload();
    if (!this.scope.current()) return ok(outcome);
    const loaded = await vault.identityControl.followInviteJoin(join.label);
    if (!this.scope.current()) return ok(outcome);
    vault.firstRunJoin = { kind: FirstRunJoinKind.None };
    vault.keyringRecovery = { kind: KeyringRecoveryKind.None };
    const connected = await connect();
    if (loaded.isErr()) {
      vault.errorMsg = vault.t(loaded.error.translationKey);
      return ok(outcome);
    }
    if (connected) {
      const request: Parameters<typeof vault.t>[0] = {
        key: I18N_KEYS.RecoveryPassphraseRecovered,
        replacements: { identity: join.label },
      };
      vault.showSuccess(vault.t(request));
    }
    return ok(outcome);
  }
}
