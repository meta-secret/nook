import type { Snippet } from "svelte";
import type { NookIdentityHealth } from "$app-wasm";
import type { IdentityCardView, IdentityVaultRow } from "./identity-card-model";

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
export type IdentityCardPanel =
  | { readonly kind: CardPanel.None }
  | { readonly kind: CardPanel.Versions; readonly content: Snippet }
  | { readonly kind: CardPanel.Unlock; readonly content: Snippet }
  | { readonly kind: CardPanel.Vault; readonly row: IdentityVaultRow }
  | { readonly kind: CardPanel.Overview; readonly content: Snippet<[string]> }
  | {
      readonly kind: CardPanel.Request;
      readonly content: Snippet<[IdentityCardView]>;
    }
  | { readonly kind: CardPanel.Protection; readonly health: NookIdentityHealth }
  | { readonly kind: CardPanel.Locked };

export enum ImportChooser {
  Closed = "closed",
  Open = "open",
}
