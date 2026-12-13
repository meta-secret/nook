import { err, ok, type Result } from "neverthrow";
import type {
  KeyringRecoveryPassphraseView,
  NookRecoveryWordsCheck,
} from "$app-wasm";
import { KeyringDirectoryLoader } from "$lib/components/keyrings/keyring-directory-loader.svelte";
import {
  FirstRunJoinKind,
  KeyringRecoveryKind,
  type KeyringJoinIntent,
} from "$lib/vault/keyring-join-wait";
import {
  KeyringManagerCalls,
  KeyringPlanFailure,
  KeyringPlanFailureKind,
  type ManagerCall,
  type KeyringActionScope,
} from "$lib/vault/keyring-plan-actions";
import {
  RecoveryWordsOutcomeKind,
  recoveryWordsOutcome,
  type RecoveryWordsOutcome,
} from "$lib/vault/recovery-words";
import { I18N_KEYS } from "../../../generated/i18n-keys";

/** Named values required by `FirstRunRecovery.recover`. */
export type FirstRunRecoveryAttempt = {
  readonly join: KeyringJoinIntent;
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
  constructor(private readonly scope: KeyringActionScope) {}

  /** The keyring's recovery passphrases, by label, from its log at the
   * provider. */
  async passphrases(
    join: KeyringJoinIntent,
  ): Promise<
    Result<readonly KeyringRecoveryPassphraseView[], KeyringPlanFailure>
  > {
    const call: ManagerCall<readonly KeyringRecoveryPassphraseView[]> = {
      failure: new KeyringPlanFailure(KeyringPlanFailureKind.RecoveryRead),
      run: async (manager) =>
        (
          await manager.recovery_passphrases_at_source(
            join.source,
            join.keyringId,
          )
        ).passphrases,
    };
    return new KeyringManagerCalls(this.scope).run(call);
  }

  /** Join with the typed words. Accepted, the keyring is set up here and
   * its provider connected, as after an approved join. */
  async recover({
    join,
    recoveryId,
    words,
    connect,
  }: FirstRunRecoveryAttempt): Promise<
    Result<RecoveryWordsOutcome, KeyringPlanFailure>
  > {
    const vault = this.scope.vault;
    const failure = new KeyringPlanFailure(KeyringPlanFailureKind.Recover);
    if (!vault.deviceProtectionReady)
      return err(failure.because(I18N_KEYS.ErrorsIdentityJoinPasskeyLocked));
    const call: ManagerCall<RecoveryKey> = {
      failure,
      run: async (manager) => {
        const start = await manager.begin_keyring_join(
          join.keyringId,
          join.label,
        );
        switch (start) {
          case "current-key":
            if (!this.scope.current()) throw failure;
            return {
              kind: RecoveryKeyKind.Checked,
              check: await manager.recover_keyring_with_passphrase(
                join.source,
                join.keyringId,
                recoveryId,
                words,
              ),
            };
          case "new-key-staged":
            manager.cancel_local_keyring_creation();
            return { kind: RecoveryKeyKind.InUse };
        }
      },
    };
    const ran = await new KeyringManagerCalls(this.scope).run(call);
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
  ): Promise<Result<RecoveryWordsOutcome, KeyringPlanFailure>> {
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
    await new KeyringDirectoryLoader(vault).reload();
    if (!this.scope.current()) return ok(outcome);
    const loaded = await vault.keyringControl.followInviteJoin(join.label);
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
