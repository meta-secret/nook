import { err, ok, type Result } from "neverthrow";
import type { Snippet } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import type { VaultState } from "$lib/vault.svelte";
import { I18N_KEYS } from "../../../../generated/i18n-keys";
import {
  provider_identity_choices,
  type CredentialCheckReport,
  type IdentityDecision,
  type IdentitySession,
  type NookProviderIdentityChoicesRequest,
  type ProviderIdentityChoice,
  type ProviderListedIdentity,
  type ProviderVaultSummary,
} from "$app-wasm";

/** A listing and the checks run on its page, for one session. */
export type IdentityChoicesRequest = {
  readonly vaults: readonly ProviderVaultSummary[];
  readonly identities: readonly ProviderListedIdentity[];
  readonly checks: readonly CredentialCheckReport[];
  readonly authenticated: boolean;
};

/** Rust could not group the listing. */
export class IdentityChoicesFailure {
  readonly translationKey = I18N_KEYS.ProviderIdentitiesChoicesFailed;
}

/**
 * Every identity a listing holds, with its standing and the decisions Rust
 * allows for it. Svelte only renders them.
 */
export function identityChoices(
  request: IdentityChoicesRequest,
): Result<readonly ProviderIdentityChoice[], IdentityChoicesFailure> {
  const session: IdentitySession = request.authenticated
    ? "identityInUse"
    : "noIdentity";
  const typed: NookProviderIdentityChoicesRequest = {
    vaults: [...request.vaults],
    identities: [...request.identities],
    checks: [...request.checks],
    session,
  };
  try {
    return ok(provider_identity_choices(typed).identities);
  } catch {
    return err(new IdentityChoicesFailure());
  }
}

/** Keyrings with the same display name use their public fingerprint to distinguish them. */
export function repeatedIdentityNames(
  choices: readonly ProviderIdentityChoice[],
): ReadonlySet<string> {
  const seen = new SvelteSet<string>();
  const repeated = new SvelteSet<string>();
  for (const { identity } of choices) {
    if (identity.name.state !== "named") continue;
    const name = identity.name.name.trim();
    if (seen.has(name)) repeated.add(name);
    seen.add(name);
  }
  return repeated;
}

/** One decision picked for one identity. */
export type IdentityPick = {
  readonly identityId: string;
  readonly decision: IdentityDecision;
};

/** One decision to run, for the identity it names. */
export type PlannedDecision = {
  readonly choice: ProviderIdentityChoice;
  readonly decision: IdentityDecision;
};

/** Drive's read-only controls in the card's header and in its body. */
export type CompactIdentityCard = {
  readonly reveal: Snippet<[ProviderIdentityChoice]>;
  readonly details: Snippet<[ProviderIdentityChoice]>;
};

export enum IdentityRunKind {
  Idle = "idle",
  Running = "running",
}

/** The decision a page runs: one at a time, started by its own button. */
export type IdentityRun =
  | { readonly kind: IdentityRunKind.Idle }
  | { readonly kind: IdentityRunKind.Running; readonly pick: IdentityPick };

/** The words for an identity's name and for each decision about it. */
export class IdentityDecisionText {
  constructor(private readonly vault: VaultState) {}

  /** The identity's name, else its three words. */
  name(choice: ProviderIdentityChoice): string {
    switch (choice.identity.name.state) {
      case "named":
        return choice.identity.name.name;
      case "unknown":
        return choice.identity.words.join("-");
    }
  }

  /** The native standing for the active device in this keyring. */
  standing(choice: ProviderIdentityChoice): string {
    const { standing } = choice;
    const vault = this.vault;
    switch (standing.kind) {
      case "thisBrowser":
        return vault.t(I18N_KEYS.AccessCheckIdentityThisBrowser);
      case "otherIdentityHere": {
        const request: Parameters<typeof vault.t>[0] = {
          key: I18N_KEYS.AccessCheckIdentityOtherHere,
          replacements: { identity: standing.identityLabel },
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
        return vault.identityInUse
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
