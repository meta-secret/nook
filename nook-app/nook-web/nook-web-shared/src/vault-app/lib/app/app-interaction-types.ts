import type { GoogleDriveAccess } from "$app-wasm";
import type { InviteKeyEntry } from "$lib/vault/invite-join-keys";

export type EnrollmentCodeUseRequest = {
  readonly code: string;
  readonly password: string;
  /** Short-lived grant acquired from a receiver-initiated Google consent. */
  readonly drive?: GoogleDriveAccess;
  /** Keys typed for providers whose key this device adds. */
  readonly keys: readonly InviteKeyEntry[];
};
