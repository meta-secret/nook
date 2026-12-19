import { on } from "svelte/events";
import { createSubscriber } from "svelte/reactivity";
import { err, ok, type Result } from "neverthrow";
import { I18N_KEYS } from "../../../generated/i18n-keys";
import { ApplicationRoutePresentation } from "$lib/content/legal";
import { ApplicationPath } from "$lib/runtime/routes";

export enum WorkspaceRoute {
  Vault = "vault",
  Setup = "setup",
  Keyrings = "keyrings",
  Overview = "overview",
  Keys = "keys",
  Vaults = "vaults",
  Settings = "settings",
  Devices = "devices",
  AddDevice = "add-device",
  Sync = "sync",
  Import = "import",
  Help = "help",
  AccessCheck = "access-check",
}

export enum WorkspaceRouteLookupKind {
  Workspace = "workspace",
  Unknown = "unknown",
}

export type WorkspaceRouteLookup =
  | { kind: WorkspaceRouteLookupKind.Workspace; route: WorkspaceRoute }
  | { kind: WorkspaceRouteLookupKind.Unknown };

const WORKSPACE_PATHS: Record<WorkspaceRoute, string> = {
  [WorkspaceRoute.Vault]: "/vault",
  [WorkspaceRoute.Setup]: "/setup",
  [WorkspaceRoute.Keyrings]: "/identities",
  [WorkspaceRoute.Overview]: "/identity",
  [WorkspaceRoute.Keys]: "/identity/keys",
  [WorkspaceRoute.Vaults]: "/identity/vaults",
  [WorkspaceRoute.Settings]: "/identity/settings",
  [WorkspaceRoute.Devices]: "/identity/devices",
  [WorkspaceRoute.AddDevice]: "/identity/devices/add",
  [WorkspaceRoute.Sync]: "/identity/sync",
  [WorkspaceRoute.Import]: "/vault/import",
  [WorkspaceRoute.Help]: "/help",
  [WorkspaceRoute.AccessCheck]: "/access-check",
};

/**
 * Paths from the previous workspace layout. They keep resolving so bookmarks
 * and enrollment links land on the page that now owns the same controls.
 */
const LEGACY_WORKSPACE_PATHS: Readonly<Record<string, WorkspaceRoute>> = {
  "/": WorkspaceRoute.Vault,
  "/app": WorkspaceRoute.Vault,
  "/simple": WorkspaceRoute.Vault,
  "/sentinel": WorkspaceRoute.Vault,
  "/devices-access": WorkspaceRoute.Keys,
  "/admin": WorkspaceRoute.Vaults,
  "/onboard": WorkspaceRoute.AddDevice,
  "/vault/devices": WorkspaceRoute.Devices,
  "/vault/sync": WorkspaceRoute.Sync,
  "/settings": WorkspaceRoute.Settings,
};

export enum WorkspaceHistoryMethod {
  Push = "pushState",
  Replace = "replaceState",
}

export enum WorkspaceNavigationOutcome {
  /** History moved to the destination and listeners were notified. */
  Navigated = "navigated",
  /** Already at the destination (or no browser history); nothing changed. */
  Unchanged = "unchanged",
}

export enum WorkspaceNavigationFailureKind {
  HistoryUpdateFailed = "history-update-failed",
}

export class WorkspaceNavigationFailure {
  readonly kind = WorkspaceNavigationFailureKind.HistoryUpdateFailed;
  readonly translationKey = I18N_KEYS.ErrorsVaultGeneric;
}

/** Build a canonical workspace URL while respecting a configured Vite base. */
export type KeyringInviteLocation = { keyringId: string; mountId: string };
export class WorkspaceLocation {
  /** History can change the setup step without changing the workspace section. */
  private static readonly trackNavigation = createSubscriber((update) =>
    on(window, "popstate", update),
  );

  /** Public invitation discovery carries no enrollment payload or workspace action. */
  static get joinRequested(): boolean {
    if (!("window" in globalThis)) return false;
    WorkspaceLocation.trackNavigation();
    return ApplicationPath.current.relative === "/join";
  }

  private origin?:
    WorkspaceRoute.Setup | WorkspaceRoute.Keyrings | WorkspaceRoute.Overview;
  private invite: { keyringId: string; mountId: string } | false = false;
  static keyringInvite(invite: KeyringInviteLocation): WorkspaceLocation {
    const location = new WorkspaceLocation(WorkspaceRoute.Setup);
    location.invite = invite;
    return location;
  }
  static currentKeyringInvite():
    { keyringId: string; mountId: string } | false {
    if (!globalThis.window) return false;
    const route = new WorkspacePath(window.location.pathname).route;
    if (
      route.kind !== WorkspaceRouteLookupKind.Workspace ||
      route.route !== WorkspaceRoute.Setup
    )
      return false;
    const query = new URLSearchParams(window.location.search);
    const keyringId = query.get("keyring");
    const mountId = query.get("mount");
    return query.get("step") === "invite" && keyringId && mountId
      ? { keyringId, mountId }
      : false;
  }
  constructor(readonly route: WorkspaceRoute) {}

  get cloudPicker(): boolean {
    return this.route === WorkspaceRoute.Setup && Boolean(this.origin);
  }

  get fromKeyring(): boolean {
    return this.origin === WorkspaceRoute.Keyrings || this.fromOverview;
  }

  get fromOverview(): boolean {
    return this.origin === WorkspaceRoute.Overview;
  }

  static current(route: WorkspaceRoute): WorkspaceLocation {
    WorkspaceLocation.trackNavigation();
    if (route === WorkspaceRoute.Import || route === WorkspaceRoute.AddDevice) {
      const from = new URLSearchParams(window.location.search).get("from");
      if (route === WorkspaceRoute.Import && from === "keyring")
        return WorkspaceLocation.keyringImport;
      if (route === WorkspaceRoute.AddDevice && from === "overview")
        return WorkspaceLocation.overviewAddDevice;
    }
    if (route !== WorkspaceRoute.Setup) return new WorkspaceLocation(route);
    const invite = WorkspaceLocation.currentKeyringInvite();
    if (invite) return WorkspaceLocation.keyringInvite(invite);
    const query = new URLSearchParams(window.location.search);
    if (query.get("step") !== "cloud") return new WorkspaceLocation(route);
    if (query.get("from") === "overview")
      return WorkspaceLocation.overviewCloudSetup;
    return query.get("from") === "keyring"
      ? WorkspaceLocation.keyringCloudSetup
      : WorkspaceLocation.cloudSetup;
  }

  static get cloudSetup(): WorkspaceLocation {
    const location = new WorkspaceLocation(WorkspaceRoute.Setup);
    location.origin = WorkspaceRoute.Setup;
    return location;
  }

  static get keyringCloudSetup(): WorkspaceLocation {
    const location = new WorkspaceLocation(WorkspaceRoute.Setup);
    location.origin = WorkspaceRoute.Keyrings;
    return location;
  }
  static get overviewCloudSetup(): WorkspaceLocation {
    const location = new WorkspaceLocation(WorkspaceRoute.Setup);
    location.origin = WorkspaceRoute.Overview;
    return location;
  }

  static get overviewAddDevice(): WorkspaceLocation {
    const location = new WorkspaceLocation(WorkspaceRoute.AddDevice);
    location.origin = WorkspaceRoute.Overview;
    return location;
  }

  static get keyringImport(): WorkspaceLocation {
    const location = new WorkspaceLocation(WorkspaceRoute.Import);
    location.origin = WorkspaceRoute.Keyrings;
    return location;
  }

  get path(): string {
    const route = this.route;

    const path = new ApplicationRoutePresentation(
      WORKSPACE_PATHS[route],
    ).appPath();
    if (this.invite) {
      const values: Record<string, string> = {
        step: "invite",
        keyring: this.invite.keyringId,
        mount: this.invite.mountId,
      };
      const query = new URLSearchParams(values);
      return path + "?" + query;
    }
    if (route === WorkspaceRoute.AddDevice && this.fromOverview)
      return path + "?from=overview";
    if (route === WorkspaceRoute.Import && this.fromKeyring)
      return path + "?from=keyring";
    if (this.fromOverview) return path + "?step=cloud&from=overview";
    if (this.fromKeyring) return path + "?step=cloud&from=keyring";
    return this.cloudPicker ? path + "?step=cloud" : path;
  }
  navigate(
    historyMethod: WorkspaceHistoryMethod = WorkspaceHistoryMethod.Push,
  ): Result<WorkspaceNavigationOutcome, WorkspaceNavigationFailure> {
    if (!("window" in globalThis))
      return ok(WorkspaceNavigationOutcome.Unchanged);
    const path = this.path;
    try {
      const nextUrl = new URL(path, window.location.href);
      if (
        window.location.pathname === nextUrl.pathname &&
        window.location.search === nextUrl.search &&
        window.location.hash === ""
      )
        return ok(WorkspaceNavigationOutcome.Unchanged);
      const historyState: Parameters<typeof window.history.pushState>[0] = {};
      window.history[historyMethod](historyState, "", path);
      window.dispatchEvent(new PopStateEvent("popstate"));
      return ok(WorkspaceNavigationOutcome.Navigated);
    } catch {
      return err(new WorkspaceNavigationFailure());
    }
  }
}

/** Resolve a safe, non-sensitive workspace pathname. */
export class WorkspacePath {
  constructor(private readonly request: string) {}
  get route(): WorkspaceRouteLookup {
    const normalized = new ApplicationPath(this.request).workspaceRelative;
    const legacy = LEGACY_WORKSPACE_PATHS[normalized];
    if (legacy) {
      return { kind: WorkspaceRouteLookupKind.Workspace, route: legacy };
    }
    for (const route of Object.values(WorkspaceRoute)) {
      if (WORKSPACE_PATHS[route] === normalized) {
        return { kind: WorkspaceRouteLookupKind.Workspace, route };
      }
    }
    return { kind: WorkspaceRouteLookupKind.Unknown };
  }
}
