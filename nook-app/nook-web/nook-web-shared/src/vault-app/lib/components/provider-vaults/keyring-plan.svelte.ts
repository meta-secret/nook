import { err, ok, type Result } from "neverthrow";
import type { Snippet } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import type { VaultState } from "$lib/vault.svelte";
import { I18N_KEYS } from "../../../../generated/i18n-keys";
import {
  provider_keyring_choices,
  type CredentialCheckReport,
  type KeyringDecision,
  type KeyringSession,
  type NookProviderKeyringChoicesRequest,
  type ProviderKeyringChoice,
  type ProviderListedKeyring,
  type ProviderVaultSummary,
} from "$app-wasm";

/** A listing and the checks run on its page, for one session. */
export type KeyringChoicesRequest = {
  readonly vaults: readonly ProviderVaultSummary[];
  readonly keyrings: readonly ProviderListedKeyring[];
  readonly checks: readonly CredentialCheckReport[];
  readonly authenticated: boolean;
};

/** Rust could not group the listing. */
export class KeyringChoicesFailure {
  readonly translationKey = I18N_KEYS.ProviderIdentitiesChoicesFailed;
}

/**
 * Every keyring a listing holds, with its standing and the decisions Rust
 * allows for it. Svelte only renders them.
 */
export function keyringChoices(
  request: KeyringChoicesRequest,
): Result<readonly ProviderKeyringChoice[], KeyringChoicesFailure> {
  const session: KeyringSession = request.authenticated
    ? "keyringInUse"
    : "noKeyring";
  const typed: NookProviderKeyringChoicesRequest = {
    vaults: [...request.vaults],
    keyrings: [...request.keyrings],
    checks: [...request.checks],
    session,
  };
  try {
    return ok(provider_keyring_choices(typed).keyrings);
  } catch {
    return err(new KeyringChoicesFailure());
  }
}

/** Keyrings with the same display name use their public fingerprint to distinguish them. */
export function repeatedKeyringNames(
  choices: readonly ProviderKeyringChoice[],
): ReadonlySet<string> {
  const seen = new SvelteSet<string>();
  const repeated = new SvelteSet<string>();
  for (const { keyring } of choices) {
    if (keyring.name.state !== "named") continue;
    const name = keyring.name.name.trim();
    if (seen.has(name)) repeated.add(name);
    seen.add(name);
  }
  return repeated;
}

/** One decision picked for one keyring. */
export type KeyringPick = {
  readonly keyringId: string;
  readonly decision: KeyringDecision;
};

/** One decision to run, for the keyring it names. */
export type PlannedDecision = {
  readonly choice: ProviderKeyringChoice;
  readonly decision: KeyringDecision;
};

/** Drive's passkey check control. */
export type CompactKeyringCard = {
  readonly reveal: Snippet<[ProviderKeyringChoice]>;
};

export enum KeyringRunKind {
  Idle = "idle",
  Running = "running",
}

/** The decision a page runs: one at a time, started by its own button. */
export type KeyringRun =
  | { readonly kind: KeyringRunKind.Idle }
  | { readonly kind: KeyringRunKind.Running; readonly pick: KeyringPick };

/** The words for a keyring's name and for each decision about it. */
export class KeyringDecisionText {
  constructor(private readonly vault: VaultState) {}

  /** The keyring's name, else its three words. */
  name(choice: ProviderKeyringChoice): string {
    switch (choice.keyring.name.state) {
      case "named":
        return choice.keyring.name.name;
      case "unknown":
        return choice.keyring.words.join("-");
    }
  }

  /** The native standing for the active device in this keyring. */
  standing(choice: ProviderKeyringChoice): string {
    const { standing } = choice;
    const vault = this.vault;
    switch (standing.kind) {
      case "thisBrowser":
        return vault.t(I18N_KEYS.AccessCheckIdentityThisBrowser);
      case "otherKeyringHere": {
        const request: Parameters<typeof vault.t>[0] = {
          key: I18N_KEYS.AccessCheckIdentityOtherHere,
          replacements: { identity: standing.keyringLabel },
        };
        return vault.t(request);
      }
      case "openedByPasskey": {
        const request: Parameters<typeof vault.t>[0] = {
          key: I18N_KEYS.AccessCheckIdentityOpenedBy,
          replacements: { id: standing.passkey },
        };
        return vault.t(request);
      }
      case "joinRequested":
        return vault.t(I18N_KEYS.AccessCheckIdentityRequested);
      case "joinDenied":
        return vault.t(I18N_KEYS.AccessCheckIdentityJoinDenied);
      case "joinApproved":
        return vault.t(I18N_KEYS.AccessCheckIdentityJoinApproved);
      case "passkeyInUse":
        return vault.t(I18N_KEYS.AccessCheckIdentityPasskeyInUse);
      case "deviceKeyNotMember":
        return vault.t(I18N_KEYS.FirstRunIdentityNotMember);
      case "notOpened":
        return vault.t(I18N_KEYS.AccessCheckIdentityNotOpened);
      case "unchecked":
        return vault.t(I18N_KEYS.AccessCheckIdentityUnchecked);
    }
  }

  /** What one decision does, said for the screen it is on. */
  decision(entry: PlannedDecision): string {
    const vault = this.vault;
    switch (entry.decision) {
      case "addToBrowser":
        if (entry.choice.standing.kind === "unchecked")
          return vault.t(I18N_KEYS.ProviderVaultsTryPasskey);
        return vault.keyringInUse
          ? vault.t(I18N_KEYS.ProviderIdentitiesAdd)
          : vault.t(I18N_KEYS.ProviderVaultsOpenKeyring);
      case "recoverWithPassphrase":
        return vault.t(I18N_KEYS.RecoveryPassphraseRecoverAction);
      case "addWithPasskeyInUse":
        return vault.t(I18N_KEYS.ProviderIdentitiesAdd);
      case "askToJoin":
        return vault.t(I18N_KEYS.ProviderIdentitiesAskToJoin);
      case "finishJoining":
        return entry.choice.standing.kind === "thisBrowser"
          ? vault.t(I18N_KEYS.ProviderVaultsOpenKeyring)
          : vault.t(I18N_KEYS.ProviderIdentitiesFinishJoining);
    }
  }

  /** What one decision needs from the user, under its name. */
  detail(entry: PlannedDecision): string {
    const vault = this.vault;
    switch (entry.decision) {
      case "addToBrowser":
        return vault.t(I18N_KEYS.ProviderIdentitiesPasskeyDetail);
      case "addWithPasskeyInUse":
        return vault.t(I18N_KEYS.ProviderIdentitiesPasskeyInUseDetail);
      case "recoverWithPassphrase":
        return vault.t(I18N_KEYS.ProviderIdentitiesWordsDetail);
      case "askToJoin":
        return vault.t(I18N_KEYS.ProviderIdentitiesAskToJoinDetail);
      case "finishJoining":
        return entry.choice.standing.kind === "thisBrowser"
          ? vault.t(I18N_KEYS.AccessCheckIdentityThisBrowser)
          : vault.t(I18N_KEYS.ProviderIdentitiesFinishJoiningDetail);
    }
  }
}
