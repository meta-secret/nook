type EnrollmentApplicationRoot = {
  readonly siteRoot: string;
  readonly appKind: VaultApplication;
};

type EnrollmentSiteRootSources = {
  readonly appKind: VaultApplication;
  readonly configuredUrl: string;
  readonly servingOrigin: string;
  readonly pathname: string;
  readonly basePath: string;
};

type EnrollmentLinkRequest = {
  readonly code: string;
  readonly baseUrl: string;
};
import {
  build_enrollment_link,
  configured_vault_application,
  normalize_enrollment_code,
  VaultApplication,
} from "$app-wasm";
import { ApplicationPath } from "$lib/runtime/routes";

const ENROLLMENT_HASH_PREFIX = "#enroll=";

enum EnrollmentHistoryState {
  EnrollmentConsumed = "enrollment-consumed",
}

export enum EnrollmentLocationKind {
  Absent = "absent",
  Consumed = "consumed",
}

export type EnrollmentLocation =
  | { kind: EnrollmentLocationKind.Absent }
  | { kind: EnrollmentLocationKind.Consumed; payload: string };

enum EnrollmentUrlCodeKind {
  Absent = "absent",
  Present = "present",
}

type EnrollmentUrlCode =
  | { kind: EnrollmentUrlCodeKind.Absent }
  | { kind: EnrollmentUrlCodeKind.Present; code: string };

function isIsolatedVaultApplication(appKind: VaultApplication): boolean {
  return (
    appKind === VaultApplication.Simple || appKind === VaultApplication.Sentinel
  );
}

/** Owns enrollment URL consumption and history cleanup for its browser host. */
class EnrollmentBrowser {
  constructor(private readonly browser: typeof globalThis) {}

  enrollmentAppRootUrl({
    siteRoot,
    appKind,
  }: EnrollmentApplicationRoot): string {
    const normalized = siteRoot.replace(/\/$/, "");
    if (isIsolatedVaultApplication(appKind)) {
      return `${normalized}/`;
    }
    return normalized.endsWith("/app")
      ? `${normalized}/`
      : `${normalized}/app/`;
  }

  /** Pinned releases invite devices to the same release on the serving origin. */
  enrollmentSiteRoot({
    appKind,
    configuredUrl,
    servingOrigin,
    pathname,
    basePath,
  }: EnrollmentSiteRootSources): string {
    if (isIsolatedVaultApplication(appKind)) {
      return servingOrigin + new ApplicationPath(pathname).releaseMount;
    }
    return configuredUrl || `${servingOrigin}${basePath}`;
  }

  /** The Drive rendezvous contains no invite material or current-page parameters. */
  joinAddress(sources: EnrollmentSiteRootSources): string | false {
    if (sources.appKind === VaultApplication.Sentinel) return false;
    const serving = this.publicSite(sources.servingOrigin);
    if (!serving) return false;
    if (sources.appKind === VaultApplication.Simple) {
      const route = new ApplicationPath(sources.pathname);
      return serving.origin + route.link("join");
    }
    const site = this.publicSite(this.enrollmentSiteRoot(sources));
    if (!site) return false;
    const mount = site.pathname.replace(/\/$/, "").replace(/\/app$/, "");
    return `${site.origin}${mount}/join`;
  }

  private publicSite(root: string): URL | false {
    if (!URL.canParse(root)) return false;
    const site = new URL(root);
    const host = site.hostname.replace(/\.$/, "");
    if (
      site.protocol !== "https:" ||
      site.username ||
      site.password ||
      site.search ||
      site.hash ||
      !host.includes(".") ||
      host.endsWith(".localhost") ||
      host.endsWith(".local") ||
      /^[\d.]+$/.test(host)
    )
      return false;
    return site;
  }

  getJoinAddress(): string | false {
    if (!("window" in this.browser)) return false;
    return this.joinAddress(this.siteSources());
  }

  private siteSources(): EnrollmentSiteRootSources {
    return {
      appKind: configured_vault_application(),
      configuredUrl: ((...[v = ""]) => v)(
        import.meta.env.VITE_PUBLIC_APP_URL,
      ).trim(),
      servingOrigin: this.browser.window.location.origin,
      pathname: this.browser.window.location.pathname,
      basePath: ((...[v = "/"]) => v)(import.meta.env.BASE_URL).replace(
        /\/$/,
        "",
      ),
    };
  }

  getEnrollmentLinkBase(): string {
    if (!("window" in this.browser)) return "";
    const sources = this.siteSources();
    const enrollmentAppRootUrlArgs: Parameters<
      typeof this.enrollmentAppRootUrl
    >[0] = {
      siteRoot: this.enrollmentSiteRoot(sources),
      appKind: sources.appKind,
    };
    return this.enrollmentAppRootUrl(enrollmentAppRootUrlArgs);
  }

  buildEnrollmentLink({ code, baseUrl }: EnrollmentLinkRequest): string {
    return build_enrollment_link(code, baseUrl);
  }

  consumeEnrollmentFromLocation(): EnrollmentLocation {
    if (!("window" in this.browser)) {
      return { kind: EnrollmentLocationKind.Absent };
    }

    const url = new URL(this.browser.window.location.href);
    const raw = this.enrollmentCodeFromUrl(url);

    if (raw.kind === EnrollmentUrlCodeKind.Absent) {
      return { kind: EnrollmentLocationKind.Absent };
    }

    const replaceStateArgs: Parameters<
      typeof this.browser.history.replaceState
    >[0] = {
      state: EnrollmentHistoryState.EnrollmentConsumed,
    };
    this.browser.history.replaceState(
      replaceStateArgs,
      "",
      `${url.pathname}${url.search}${url.hash}`,
    );
    return {
      kind: EnrollmentLocationKind.Consumed,
      payload: normalize_enrollment_code(raw.code),
    };
  }

  private enrollmentCodeFromUrl(url: URL): EnrollmentUrlCode {
    if (url.hash.startsWith(ENROLLMENT_HASH_PREFIX)) {
      const fragment = url.hash.slice(ENROLLMENT_HASH_PREFIX.length);
      url.hash = "";
      url.searchParams.delete("enroll");
      try {
        return {
          kind: EnrollmentUrlCodeKind.Present,
          code: decodeURIComponent(fragment),
        };
      } catch {
        return { kind: EnrollmentUrlCodeKind.Present, code: "" };
      }
    }
    if (url.searchParams.has("enroll")) {
      const code = url.searchParams.get("enroll") || "";
      url.searchParams.delete("enroll");
      return { kind: EnrollmentUrlCodeKind.Present, code };
    }
    return { kind: EnrollmentUrlCodeKind.Absent };
  }
}

export const enrollmentBrowser = new EnrollmentBrowser(globalThis);
