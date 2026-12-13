import type { DashboardView } from "$lib/components/devices-access-dashboard-state";
import type { KeyringDirectoryEntry } from "$lib/components/devices-access/keyring-directory-view";

export enum KeysLoadKind {
  Loading = "loading",
  Ready = "ready",
  Failed = "failed",
}

/** What the Keys page has read about the unlocked keyring. */
export type KeysLoad =
  | { readonly kind: KeysLoadKind.Loading }
  | { readonly kind: KeysLoadKind.Failed }
  | {
      readonly kind: KeysLoadKind.Ready;
      readonly keyring: KeyringDirectoryEntry;
      readonly view: DashboardView;
    };
