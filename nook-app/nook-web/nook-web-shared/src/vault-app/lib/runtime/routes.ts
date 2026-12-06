/** Relative builds can be served at the root, a preview mount, or an exact release. */
const SPLIT_APP_MOUNT = /^\/(?:simple|sentinel)(?=\/|$)/;
const RELEASE_MOUNT =
  /^\/releases\/v\d+\.\d+\.\d+(?:-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?(?:\+[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?(?=\/|$)/;

export class ApplicationPath {
  constructor(private readonly pathname: string) {}

  static get current(): ApplicationPath {
    return new ApplicationPath(
      "window" in globalThis ? window.location.pathname : "/",
    );
  }

  private get mount(): string {
    const base = import.meta.env.BASE_URL;
    if (base.startsWith("/")) return base.replace(/\/$/, "");
    const match = this.pathname.match(SPLIT_APP_MOUNT);
    return match ? match[0] : this.releaseMount;
  }

  get releaseMount(): string {
    const match = this.pathname.match(RELEASE_MOUNT);
    return match ? match[0] : "";
  }

  /** Build an absolute link so navigating from a nested page never stacks paths. */
  link(route: string): string {
    return `${this.mount}/${route.replace(/^\//, "")}`;
  }

  /** Decode only the complete mount segment, ignoring one terminal slash. */
  get relative(): string {
    const path = this.pathname.replace(/\/$/, "");
    const mount = this.mount;
    if (path === mount) return "/";
    if (path.startsWith(`${mount}/`)) return path.slice(mount.length);
    return path || "/";
  }

  /** Absolute-base deployments also accepted split-app bookmarks for workspaces. */
  get workspaceRelative(): string {
    const route = this.relative;
    if (import.meta.env.BASE_URL.startsWith("/"))
      return route.replace(SPLIT_APP_MOUNT, "") || "/";
    return route;
  }
}
