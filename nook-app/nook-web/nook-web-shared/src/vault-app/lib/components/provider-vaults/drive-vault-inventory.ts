import type {
  CredentialCheckReport,
  NookGoogleDriveVaultListing,
  ProviderKeyringChoice,
  ProviderListedKeyring,
  ProviderVaultSummary,
} from "$app-wasm";
import type { NonEmptyReadonlyArray } from "effect/Array";
import type { KeyringChoicesFailure } from "./keyring-plan.svelte";

export enum DriveVaultInventoryKind {
  Loading = "loading",
  Loaded = "loaded",
  Failed = "failed",
}

/** What the Drive setup step knows about the account's Nook folder. */
export type DriveVaultInventory =
  | { readonly kind: DriveVaultInventoryKind.Loading; readonly token: string }
  | {
      readonly kind: DriveVaultInventoryKind.Loaded;
      readonly token: string;
      readonly listing: NookGoogleDriveVaultListing;
      readonly checks: readonly CredentialCheckReport[];
      readonly passkeyCheck: DrivePasskeyCheck;
    }
  | { readonly kind: DriveVaultInventoryKind.Failed; readonly token: string };

export enum DrivePasskeyCheckKind {
  Idle = "idle",
  Checking = "checking",
  NoMatch = "no-match",
}

type DrivePasskeyCheck =
  | { readonly kind: DrivePasskeyCheckKind.Idle }
  | {
      readonly kind: DrivePasskeyCheckKind.Checking;
      readonly keyringId: string;
    }
  | {
      readonly kind: DrivePasskeyCheckKind.NoMatch;
      readonly keyringId: string;
    };

export enum ConnectPlanKind {
  Pending = "pending",
  Ready = "ready",
}

type PendingConnection = { readonly kind: ConnectPlanKind.Pending };
export type ReadyConnection = {
  readonly kind: ConnectPlanKind.Ready;
  readonly run: () => Promise<void>;
};
type ConnectAction = PendingConnection | ReadyConnection;

export enum DriveInventoryViewKind {
  Loading = "loading",
  ReadFailed = "read-failed",
  ChoicesFailed = "choices-failed",
  Empty = "empty",
  Listed = "listed",
}

/** Only the current account's successfully grouped listing can connect. */
export type DriveInventoryView =
  | {
      readonly kind: DriveInventoryViewKind.Loading;
      readonly action: PendingConnection;
    }
  | { readonly kind: DriveInventoryViewKind.ReadFailed }
  | {
      readonly kind: DriveInventoryViewKind.ChoicesFailed;
      readonly failure: KeyringChoicesFailure;
    }
  | {
      readonly kind: DriveInventoryViewKind.Empty;
      readonly root: NookGoogleDriveVaultListing["root"];
      readonly action: ReadyConnection;
    }
  | {
      readonly kind: DriveInventoryViewKind.Listed;
      readonly choices: NonEmptyReadonlyArray<ProviderKeyringChoice>;
      readonly action: ReadyConnection;
    };

/** How the step shows its one action. */
export enum ConnectButtonLook {
  /** The step's primary button. */
  Primary = "primary",
  /** "Create a new keyring" under the listed keyrings: the keyring in
   * use is saved on the provider as a new one. */
  NewKeyring = "new-keyring",
}

export type ConnectButtonAppearance = {
  readonly busy: boolean;
  readonly label: string;
  /** The new-keyring option's second line; the primary button has none. */
  readonly detail: string;
  readonly look: ConnectButtonLook;
};

export type ConnectPlanButton = ConnectButtonAppearance & {
  readonly action: ConnectAction;
};

/** The vaults a found Nook root holds; none before it is listed. */
/** The vaults a listing holds and the keyrings they are filed under. */
export type ListedVaults = {
  readonly vaults: readonly ProviderVaultSummary[];
  readonly keyrings: readonly ProviderListedKeyring[];
};

/** A Drive account without a Nook root holds no vaults. */
export function listedVaults(
  listing: NookGoogleDriveVaultListing,
): ListedVaults {
  switch (listing.root) {
    case "found":
      return listing.listing;
    case "absent":
      return { vaults: [], keyrings: [] };
  }
}
