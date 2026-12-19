import type { NookDevicePassphraseSetup } from "$app-wasm";
import type { UnlockDestination } from "./keyrings/card-unlock";

export enum DevicePassphrasePromptKind {
  Closed,
  Keyring,
  Vault,
}

export type DevicePassphrasePrompt =
  | { readonly kind: DevicePassphrasePromptKind.Closed }
  | {
      readonly kind: DevicePassphrasePromptKind.Keyring;
      readonly epoch: number;
    }
  | {
      readonly kind: DevicePassphrasePromptKind.Vault;
      readonly epoch: number;
      readonly destination: UnlockDestination;
    };

export enum DevicePassphraseStage {
  Generating,
  Revealing,
  Confirming,
  Submitting,
  Unlocking,
  Closed,
}

/** Whether the confirmation field holds a checked entry that differs from
 * the shown words. Rust compares the entry; the setup stays usable. */
export enum DevicePassphraseCheck {
  Unchecked,
  Differs,
}

export type DevicePassphraseFormState =
  | { readonly kind: DevicePassphraseStage.Generating }
  | {
      readonly kind: DevicePassphraseStage.Revealing;
      readonly setup: NookDevicePassphraseSetup;
    }
  | {
      readonly kind: DevicePassphraseStage.Confirming;
      readonly setup: NookDevicePassphraseSetup;
      readonly check: DevicePassphraseCheck;
    }
  | { readonly kind: DevicePassphraseStage.Submitting }
  | { readonly kind: DevicePassphraseStage.Unlocking }
  | { readonly kind: DevicePassphraseStage.Closed };

export enum DevicePassphraseFieldKind {
  Detached,
  Mounted,
}

export type DevicePassphraseField =
  | { readonly kind: DevicePassphraseFieldKind.Detached }
  | {
      readonly kind: DevicePassphraseFieldKind.Mounted;
      readonly node: HTMLInputElement;
    };
