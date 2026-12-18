import type { NookWordPinSetup } from "$app-wasm";
import type { UnlockDestination } from "./keyrings/card-unlock";

export enum WordPinPromptKind {
  Closed,
  Keyring,
  Vault,
}

export type WordPinPrompt =
  | { readonly kind: WordPinPromptKind.Closed }
  | { readonly kind: WordPinPromptKind.Keyring; readonly epoch: number }
  | {
      readonly kind: WordPinPromptKind.Vault;
      readonly epoch: number;
      readonly destination: UnlockDestination;
    };

export enum WordPinStage {
  Generating,
  Revealing,
  Confirming,
  Submitting,
  Unlocking,
  Closed,
}

/** Whether the confirmation field holds a checked entry that differs from
 * the shown words. Rust compares the entry; the setup stays usable. */
export enum WordPinCheck {
  Unchecked,
  Differs,
}

export type WordPinFormState =
  | { readonly kind: WordPinStage.Generating }
  | { readonly kind: WordPinStage.Revealing; readonly setup: NookWordPinSetup }
  | {
      readonly kind: WordPinStage.Confirming;
      readonly setup: NookWordPinSetup;
      readonly check: WordPinCheck;
    }
  | { readonly kind: WordPinStage.Submitting }
  | { readonly kind: WordPinStage.Unlocking }
  | { readonly kind: WordPinStage.Closed };

export enum WordPinFieldKind {
  Detached,
  Mounted,
}

export type WordPinField =
  | { readonly kind: WordPinFieldKind.Detached }
  | {
      readonly kind: WordPinFieldKind.Mounted;
      readonly node: HTMLInputElement;
    };
