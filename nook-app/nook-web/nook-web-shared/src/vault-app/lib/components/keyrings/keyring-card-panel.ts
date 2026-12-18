import type { Snippet } from "svelte";
import type { NookKeyringHealth } from "$app-wasm";
import type { KeyringCardView, KeyringVaultRow } from "./keyring-card-model";

export enum CardPanel {
  None = "none",
  Versions = "versions",
  Unlock = "unlock",
  Vault = "vault",
  Overview = "overview",
  Request = "request",
  Protection = "protection",
  Locked = "locked",
}

/** Exactly one destination beside the card. Only the chosen destination
 * carries its renderable content or row. */
export type KeyringCardPanel =
  | { readonly kind: CardPanel.None }
  | { readonly kind: CardPanel.Versions; readonly content: Snippet }
  | { readonly kind: CardPanel.Unlock; readonly content: Snippet }
  | { readonly kind: CardPanel.Vault; readonly row: KeyringVaultRow }
  | { readonly kind: CardPanel.Overview; readonly content: Snippet<[string]> }
  | {
      readonly kind: CardPanel.Request;
      readonly content: Snippet<[KeyringCardView]>;
    }
  | { readonly kind: CardPanel.Protection; readonly health: NookKeyringHealth }
  | { readonly kind: CardPanel.Locked };

export enum ImportChooser {
  Closed = "closed",
  Open = "open",
}

/** The checklist beside the card opens only from its row on the card. */
export enum ProtectionGuide {
  Closed = "closed",
  Open = "open",
}
