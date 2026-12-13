import {
  WorkspaceLocation,
  type WorkspaceRoute,
} from "$lib/app/workspace-route";

export enum UnlockPageKind {
  /** Open the workspace on this page. */
  Route = "route",
  /** Connect the existing vault from its keyring checklist or overview. */
  KeyringCloud = "keyring-cloud",
  /** Import was explicitly chosen on the keyring card. */
  KeyringImport = "keyring-import",
  /** Stay where the URL is (an extension consent or another non-workspace
   * page that waits for the unlock). */
  Stay = "stay",
}

type RoutedUnlockPage =
  | { readonly kind: UnlockPageKind.Route; readonly route: WorkspaceRoute }
  | {
      readonly kind: UnlockPageKind.KeyringCloud;
      readonly location: WorkspaceLocation;
    }
  | { readonly kind: UnlockPageKind.KeyringImport };

export type UnlockPage =
  RoutedUnlockPage | { readonly kind: UnlockPageKind.Stay };

/** A resumed route keeps its own intent. Only a card action supplies a new one. */
export function unlockLocation(page: RoutedUnlockPage): WorkspaceLocation {
  switch (page.kind) {
    case UnlockPageKind.Route:
      return WorkspaceLocation.current(page.route);
    case UnlockPageKind.KeyringCloud:
      return page.location;
    case UnlockPageKind.KeyringImport:
      return WorkspaceLocation.keyringImport;
  }
}

/** Where unlocking from a card leads: a vault, and the page it opens on. */
export type UnlockDestination = {
  readonly storeId: string;
  readonly page: UnlockPage;
};
