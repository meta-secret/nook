import { Effect } from "effect";
import { I18N_KEYS as K } from "../../../generated/i18n-keys";
import {
  configured_vault_application,
  VaultApplication,
  inspect_simple_local_formats,
  simple_compatibility_kinds,
  simple_release_compatibility,
  simple_release_kinds,
  simple_release_switcher,
  type NookAppLocale,
} from "$app-wasm";
import { ApplicationPath } from "$lib/runtime/routes";

type ReleaseIndexResponse = Response;
export type CompatibilityReport = ReturnType<
  typeof simple_release_compatibility
>;
export type CompatibilityGroup = CompatibilityReport["groups"][number];

export enum StorageObservationStatus {
  Observed = "observed",
  Absent = "absent",
  Unsupported = "unsupported",
  Unversioned = "unversioned",
}

export enum DeviceCheckPhase {
  Idle,
  Checking,
  Unavailable,
  Complete,
}

export type DeviceCheck =
  | {
      phase:
        | DeviceCheckPhase.Idle
        | DeviceCheckPhase.Checking
        | DeviceCheckPhase.Unavailable;
    }
  | {
      phase: DeviceCheckPhase.Complete;
      report: CompatibilityReport;
      selection: number;
    };

/** Published archives share their deployment's current release chooser. */
class SimpleReleaseArchive {
  get unifiedDevelopment(): boolean {
    return (
      import.meta.env.DEV &&
      configured_vault_application() === VaultApplication.UnifiedDevelopment
    );
  }

  get supported(): boolean {
    return (
      configured_vault_application() === VaultApplication.Simple ||
      this.unifiedDevelopment
    );
  }

  get kinds(): ReturnType<typeof simple_release_kinds> {
    return simple_release_kinds();
  }

  get compatibilityKinds(): ReturnType<typeof simple_compatibility_kinds> {
    return simple_compatibility_kinds();
  }

  directLabel(contents: CompatibilityGroup["contents"]) {
    const kinds = this.compatibilityKinds;
    if (contents === kinds.vaultAndKeyring) return K.CompatibilityDirectBoth;
    if (contents === kinds.vault) return K.CompatibilityDirectVault;
    if (contents === kinds.keyring) return K.CompatibilityDirectKeyring;
    return K.CompatibilityDirect;
  }

  async inspect(
    listing: ReturnType<SimpleReleaseArchive["load"]>,
  ): Promise<CompatibilityReport> {
    const [local, model] = await Promise.all([
      inspect_simple_local_formats(),
      listing,
    ]);
    return simple_release_compatibility(model.catalogText, local);
  }

  get href(): string {
    const path = ApplicationPath.current;
    return path.releaseMount ? "/releases/" : path.link("/releases/");
  }

  get matches(): boolean {
    const path = ApplicationPath.current.relative;
    return (
      path === "/releases" ||
      path === "/releases/ru" ||
      path === "/releases/ru.html"
    );
  }

  get locale(): NookAppLocale {
    return ApplicationPath.current.relative.startsWith("/releases/ru")
      ? "ru"
      : "en";
  }

  localizedHref(locale: NookAppLocale): string {
    return locale === "ru" ? this.href + "ru" : this.href;
  }

  focusEntry(): void {
    const link = document.querySelector<HTMLAnchorElement>(
      '[data-testid="dashboard-nook-versions"]',
    );
    const disclosure = link?.closest("details");
    if (disclosure) disclosure.open = true;
    const target =
      link ||
      document.querySelector<HTMLElement>('[data-testid="identity-switcher"]');
    target?.focus();
  }

  open = (event: MouseEvent): void => {
    if (
      ApplicationPath.current.releaseMount ||
      event.defaultPrevented ||
      event.button !== 0 ||
      event.metaKey ||
      event.ctrlKey ||
      event.shiftKey ||
      event.altKey
    )
      return;
    const link = event.currentTarget;
    if (!(link instanceof HTMLAnchorElement)) return;
    event.preventDefault();
    const state: Record<PropertyKey, never> = {};
    window.history.pushState(state, "", link.href);
    window.dispatchEvent(new PopStateEvent("popstate"));
  };

  private async request(method: string) {
    const options: RequestInit = {
      method,
      mode: "same-origin",
      redirect: "error",
      credentials: "same-origin",
      cache: "no-cache",
      referrerPolicy: "no-referrer",
    };
    return Effect.runPromise(
      Effect.result(
        Effect.tryPromise(() => fetch("/releases/index.json", options)),
      ),
    );
  }

  private json(response: ReleaseIndexResponse): boolean {
    const mime = response.headers.get("content-type")?.split(";")[0];
    return (
      response.status === 200 &&
      mime?.trim().toLowerCase() === "application/json"
    );
  }

  async available(): Promise<boolean> {
    const result = await this.request("HEAD");
    return result._tag === "Success" && this.json(result.success);
  }

  model(catalog = "") {
    const stamp = document.getElementById("nook-release-build");
    const view = simple_release_switcher(
      stamp?.textContent || "",
      catalog,
      window.location.pathname,
    );
    return { ...view, catalogText: catalog };
  }

  displayVersion(build: ReturnType<SimpleReleaseArchive["model"]>["build"]) {
    return "version" in build && "display" in build.version
      ? build.version.display
      : "";
  }

  async load(): Promise<ReturnType<SimpleReleaseArchive["model"]>> {
    const response = await this.request("GET");
    if (response._tag === "Failure" || !this.json(response.success))
      return this.model();
    const text = await Effect.runPromise(
      Effect.result(Effect.tryPromise(() => response.success.text())),
    );
    return this.model(text._tag === "Success" ? text.success : "");
  }
}
export const simpleReleaseArchive = new SimpleReleaseArchive();
