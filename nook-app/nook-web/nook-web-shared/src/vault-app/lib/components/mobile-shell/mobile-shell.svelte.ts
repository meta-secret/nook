/**
 * The phone shell of the unlocked workspace: four labelled tabs, full pages
 * pushed over a tab with a Back box, and standalone pages for short choices.
 * Where the shell stands comes from the workspace section, which owns the
 * URL; only pages with no route of their own (a secret's detail, versions,
 * advanced details) and the active choice page live here.
 */
import { MediaQuery } from "svelte/reactivity";
import { NookKeyringHealthStage, type KeyringControlSnapshot } from "$app-wasm";
import {
  KeysCoverageKind,
  keysCoverage,
  type KeysCoverageRequest,
} from "$lib/components/keyring-control/keyring-keys-coverage";
import { COMPACT_VIEWPORT } from "$lib/extension/installation-environment";
import { WorkspaceSection } from "$lib/vault/state/ui.svelte";

/** The bottom tabs, in order. */
export enum MobileTab {
  Secrets = "secrets",
  Sync = "sync",
  Keys = "keys",
  More = "more",
}

export const MOBILE_TABS: readonly MobileTab[] = [
  MobileTab.Secrets,
  MobileTab.Sync,
  MobileTab.Keys,
  MobileTab.More,
];

/** What fills the screen: a tab's own page, or a full page pushed over it. */
export enum MobilePage {
  Root = "root",
  /** The open vault's add form. */
  AddSecret = "add-secret",
  /** One secret, opened from the list in place of it. */
  SecretDetail = "secret-detail",
  /** Imports into the open vault. */
  Import = "import",
  /** Choosing and connecting another sync provider. */
  AddProvider = "add-provider",
  /** Inviting another device into the keyring. */
  AddDevice = "add-device",
  /** This keyring's vaults: rename and create. */
  Vaults = "vaults",
  Versions = "versions",
  /** Raw identifiers and where the keyring was created. */
  Advanced = "advanced",
}

/** Where the shell stands: the tab that is current and the page on it. */
export type MobilePlace = {
  readonly tab: MobileTab;
  readonly page: MobilePage;
};

/** The current page and whether the compact shell owns focus. */
export type MobilePageFocus = {
  readonly compact: boolean;
  readonly place: MobilePlace;
};

/** The standalone choice page replacing the current tab. */
export enum MobileSheet {
  Closed = "closed",
  Keyrings = "keyrings",
  VaultActions = "vault-actions",
  NewVault = "new-vault",
}

/** Pages the shell opens itself, apart from any workspace route. Each
 * belongs to one tab. */
export enum MobileLocalPage {
  None = "none",
  SecretDetail = "secret-detail",
  Versions = "versions",
  Advanced = "advanced",
}

/** How the routed page continues inside the shell: the workspace's own
 * steps that have no route (adding a secret or a sync provider). */
export type MobileRouteState = {
  readonly section: WorkspaceSection;
  /** The vault's add form is open. */
  readonly addingSecret: boolean;
  /** Sync is choosing or connecting another provider. */
  readonly addingProvider: boolean;
};

/** The tab and page a workspace section shows on a phone. The keyring hub
 * and its overview have no page of their own there: the open vault's
 * secrets are the home. */
export function routedPlace(section: WorkspaceSection): MobilePlace {
  switch (section) {
    case WorkspaceSection.Vault:
    case WorkspaceSection.Keyrings:
    case WorkspaceSection.Overview:
    case WorkspaceSection.Setup:
      return { tab: MobileTab.Secrets, page: MobilePage.Root };
    case WorkspaceSection.Import:
      return { tab: MobileTab.Secrets, page: MobilePage.Import };
    case WorkspaceSection.Sync:
    case WorkspaceSection.Devices:
      return { tab: MobileTab.Sync, page: MobilePage.Root };
    case WorkspaceSection.AddDevice:
      return { tab: MobileTab.Sync, page: MobilePage.AddDevice };
    case WorkspaceSection.Keys:
      return { tab: MobileTab.Keys, page: MobilePage.Root };
    case WorkspaceSection.Settings:
      return { tab: MobileTab.More, page: MobilePage.Root };
    case WorkspaceSection.Vaults:
      return { tab: MobileTab.More, page: MobilePage.Vaults };
  }
}

/** The workspace section a tab opens; its route is the tab's address. */
export function tabSection(tab: MobileTab): WorkspaceSection {
  switch (tab) {
    case MobileTab.Secrets:
      return WorkspaceSection.Vault;
    case MobileTab.Sync:
      return WorkspaceSection.Sync;
    case MobileTab.Keys:
      return WorkspaceSection.Keys;
    case MobileTab.More:
      return WorkspaceSection.Settings;
  }
}

/** The tab a page the shell opens itself belongs to. */
function localTab(page: MobileLocalPage): MobileTab {
  switch (page) {
    case MobileLocalPage.None:
    case MobileLocalPage.SecretDetail:
      return MobileTab.Secrets;
    case MobileLocalPage.Versions:
    case MobileLocalPage.Advanced:
      return MobileTab.More;
  }
}

function localPage(page: MobileLocalPage): MobilePage {
  switch (page) {
    case MobileLocalPage.None:
      return MobilePage.Root;
    case MobileLocalPage.SecretDetail:
      return MobilePage.SecretDetail;
    case MobileLocalPage.Versions:
      return MobilePage.Versions;
    case MobileLocalPage.Advanced:
      return MobilePage.Advanced;
  }
}

/** Named values required by `MobileShell.local`. */
export type MobileLocalPageChange = {
  readonly page: MobileLocalPage;
  /** Whether the page is open (a secret's detail reports its own close). */
  readonly open: boolean;
};

/** One owner for the phone shell's own state: the active choice page and
 * the page with no route. Everything else is read from the workspace. */
export class MobileShell {
  private previous: MobilePlace | false = false;

  /** The More page replaces its launcher. Follow the new heading and
   * restore the corresponding button when that page closes. Detail and
   * editor navigation own their own focus and scroll restoration. */
  focusPage({ compact, place }: MobilePageFocus): void {
    const before = this.previous;
    this.previous = compact ? place : false;
    if (!compact || !before) return;
    if (before.tab !== place.tab) {
      document.documentElement.scrollTop = 0;
      return;
    }
    if (place.tab !== MobileTab.More || before.page === place.page) return;
    if (place.page !== MobilePage.Root) {
      document.documentElement.scrollTop = 0;
      document
        .querySelector<HTMLElement>('[data-testid="mobile-page-title"]')
        ?.focus();
      return;
    }
    const buttons: Partial<Record<MobilePage, string>> = {
      [MobilePage.Vaults]: "mobile-manage-vaults",
      [MobilePage.Advanced]: "mobile-advanced",
      [MobilePage.Versions]: "dashboard-nook-versions",
    };
    const id = buttons[before.page];
    if (id)
      document.querySelector<HTMLElement>(`[data-testid="${id}"]`)?.focus();
  }

  sheet = $state<MobileSheet>(MobileSheet.Closed);
  local = $state<MobileLocalPage>(MobileLocalPage.None);

  /** Where the shell stands for the workspace's current route. */
  place({
    section,
    addingSecret,
    addingProvider,
  }: MobileRouteState): MobilePlace {
    const routed = routedPlace(section);
    if (routed.page !== MobilePage.Root) return routed;
    if (routed.tab === MobileTab.Secrets && addingSecret)
      return { tab: routed.tab, page: MobilePage.AddSecret };
    if (routed.tab === MobileTab.Sync && addingProvider)
      return { tab: routed.tab, page: MobilePage.AddProvider };
    if (localTab(this.local) !== routed.tab) return routed;
    return { tab: routed.tab, page: localPage(this.local) };
  }

  show(sheet: MobileSheet): void {
    this.sheet = sheet;
  }

  close(): void {
    this.sheet = MobileSheet.Closed;
  }

  open(page: MobileLocalPage): void {
    this.sheet = MobileSheet.Closed;
    this.local = page;
  }

  /** Open or close one page with no route; closing another page's report
   * leaves the current one alone. */
  report({ page, open }: MobileLocalPageChange): void {
    if (open) return this.open(page);
    if (this.local === page) this.local = MobileLocalPage.None;
  }

  /** Back from a page with no route. */
  back(): void {
    this.local = MobileLocalPage.None;
  }

  /** Leaving a tab closes its choice page and the pages it opened. */
  leave(): void {
    this.sheet = MobileSheet.Closed;
    this.local = MobileLocalPage.None;
  }
}

/** Named values required by `MobileAttention`: the keyring's health from
 * nook-core and what its log says about its keys. */
export type MobileAttentionSource = {
  readonly stage: NookKeyringHealthStage;
  /** App keys that open the keyring. */
  readonly keyCount: number;
  /** The keyring's projected log; `false` until it loads. */
  readonly snapshot: KeyringControlSnapshot | false;
};

/** Which tabs carry a mark: Sync while the keyring lives only in this
 * browser, Keys while one key opens it and no recovery passphrase backs it. */
export class MobileAttention {
  constructor(private readonly source: MobileAttentionSource) {}

  marks(tab: MobileTab): boolean {
    switch (tab) {
      case MobileTab.Secrets:
      case MobileTab.More:
        return false;
      case MobileTab.Sync:
        return this.source.stage === NookKeyringHealthStage.LocalOnly;
      case MobileTab.Keys:
        return this.keysUncovered();
    }
  }

  private keysUncovered(): boolean {
    const { keyCount, snapshot } = this.source;
    // Until the log loads, the keys are unknown rather than missing.
    if (snapshot === false) return false;
    const request: KeysCoverageRequest = { keyCount, snapshot };
    return keysCoverage(request) === KeysCoverageKind.Single;
  }
}

/** Whether this window is narrow enough for the phone shell: the
 * workspace's shared compact breakpoint. */
export class MobileViewport {
  private readonly query = new MediaQuery(COMPACT_VIEWPORT);

  get compact(): boolean {
    return this.query.current;
  }
}
