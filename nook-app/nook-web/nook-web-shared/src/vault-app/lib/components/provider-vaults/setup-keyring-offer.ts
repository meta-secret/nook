import type { ProviderKeyringChoice } from "$app-wasm";

/** The one button a keyring's setup card offers. */
export enum SetupKeyringOffer {
  /** A member continues: setup finishes on it. */
  Continue = "continue",
  /** Anyone else asks to join it. */
  Join = "join",
  /** A join already asked is read again. */
  Check = "check",
  /** The keyring in use, or one another keyring here holds. */
  NoAction = "no-action",
}

/** The one button Rust's setup action gives a card. */
export function setupKeyringOffer(
  choice: ProviderKeyringChoice,
): SetupKeyringOffer {
  switch (choice.setup.kind) {
    case "continue":
      return SetupKeyringOffer.Continue;
    case "inUse":
      return SetupKeyringOffer.NoAction;
    case "requestToJoin":
      return SetupKeyringOffer.Join;
    case "waiting":
      return SetupKeyringOffer.Check;
    case "unavailable":
      return SetupKeyringOffer.NoAction;
  }
}

export enum SetupRecoveryKind {
  /** Setup can join a keyring with one of its recovery passphrases. */
  Offered = "offered",
  /** Only its devices let this browser in here. */
  NotOffered = "not-offered",
}

/** Whether a setup list offers recovery with a passphrase beside joining. */
export type SetupRecovery =
  | {
      readonly kind: SetupRecoveryKind.Offered;
      readonly onRecover: (choice: ProviderKeyringChoice) => void;
    }
  | { readonly kind: SetupRecoveryKind.NotOffered };

/** Whether Rust offers recovering this keyring with one of its recovery
 * passphrases: this browser may join it and its log lists one. */
export function recoverableWithPassphrase(
  choice: ProviderKeyringChoice,
): boolean {
  switch (choice.recovery) {
    case "offered":
      return true;
    case "notOffered":
      return false;
  }
}
