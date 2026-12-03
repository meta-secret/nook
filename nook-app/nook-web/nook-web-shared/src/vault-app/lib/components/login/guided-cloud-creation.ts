import type { ProviderDraft } from "$app-wasm";

/** Keep the picker and its exact signed-in draft alive while naming the first vault. */
export type CloudCreationChoice = {
  readonly draft: ProviderDraft;
  readonly prepare: () => Promise<void> | void;
};

export class GuidedCloudCreation {
  constructor(readonly begin: (choice: CloudCreationChoice) => void) {}
}
