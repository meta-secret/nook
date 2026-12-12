import { I18N_KEYS, type I18nKey } from "../../../../generated/i18n-keys";
import { WorkspaceLocation, WorkspaceRoute } from "$lib/app/workspace-route";
import { WorkspaceSection } from "$lib/vault/state/ui.svelte";

export enum WorkspacePageScope {
  Identity = "identity",
  Vault = "vault",
  Main = "main",
  Invitation = "invitation",
}

type ReturnSection =
  | WorkspaceSection.Vault
  | WorkspaceSection.Identities
  | WorkspaceSection.Overview
  | WorkspaceSection.Setup;

export class WorkspaceBack {
  static readonly HUB = new WorkspaceBack(WorkspaceSection.Identities);
  static readonly VAULT = new WorkspaceBack(WorkspaceSection.Vault);

  constructor(readonly section: ReturnSection) {}

  via(origin: ManagementOrigin): WorkspaceBack {
    switch (origin.kind) {
      case ManagementEntry.Direct:
        return this;
      case ManagementEntry.FromSection:
        return origin.back;
    }
  }

  get labelKey(): I18nKey {
    switch (this.section) {
      case WorkspaceSection.Vault:
        return I18N_KEYS.WorkspaceBackToVault;
      case WorkspaceSection.Identities:
        return I18N_KEYS.WorkspaceBackToIdentities;
      case WorkspaceSection.Overview:
      case WorkspaceSection.Setup:
        return I18N_KEYS.CommonBack;
    }
  }
}

export enum ManagementEntry {
  Direct = "direct",
  FromSection = "from-section",
}

export type ManagementOrigin =
  | { readonly kind: ManagementEntry.Direct }
  | {
      readonly kind: ManagementEntry.FromSection;
      readonly back: WorkspaceBack;
    };

type WorkspacePage =
  | { readonly scope: WorkspacePageScope.Main; readonly section: ReturnSection }
  | { readonly scope: WorkspacePageScope.Invitation }
  | { readonly scope: WorkspacePageScope.Identity; readonly titleKey: I18nKey }
  | { readonly scope: WorkspacePageScope.Vault; readonly titleKey: I18nKey };

/** The title and scope are shared by the two workspace shells. */
export class WorkspaceNavigation {
  constructor(private readonly section: WorkspaceSection) {}

  get page(): WorkspacePage {
    const scope = WorkspacePageScope.Identity;
    switch (this.section) {
      case WorkspaceSection.Vaults:
        return { scope, titleKey: I18N_KEYS.WorkspaceSectionVaults };
      case WorkspaceSection.Sync:
        return { scope, titleKey: I18N_KEYS.WorkspaceSectionSync };
      case WorkspaceSection.Devices:
        return { scope, titleKey: I18N_KEYS.WorkspaceSectionDevices };
      case WorkspaceSection.Keys:
        return { scope, titleKey: I18N_KEYS.WorkspaceSectionKeys };
      case WorkspaceSection.Settings:
        return { scope, titleKey: I18N_KEYS.IdentityMenuBrowser };
      case WorkspaceSection.Import:
        return {
          scope: WorkspacePageScope.Vault,
          titleKey: I18N_KEYS.WorkspaceSectionImport,
        };
      case WorkspaceSection.Vault:
      case WorkspaceSection.Identities:
      case WorkspaceSection.Setup:
      case WorkspaceSection.Overview:
        return { scope: WorkspacePageScope.Main, section: this.section };
      case WorkspaceSection.AddDevice:
        return { scope: WorkspacePageScope.Invitation };
    }
  }

  /** A device detour or another management page preserves the original entry. */
  enteringManagement(origin: ManagementOrigin): ManagementOrigin {
    const page = this.page;
    switch (page.scope) {
      case WorkspacePageScope.Identity:
      case WorkspacePageScope.Vault:
      case WorkspacePageScope.Invitation:
        return origin;
      case WorkspacePageScope.Main:
        return {
          kind: ManagementEntry.FromSection,
          back: new WorkspaceBack(page.section),
        };
    }
  }

  private get invitationBack(): WorkspaceBack {
    switch (WorkspaceLocation.current(WorkspaceRoute.AddDevice).fromOverview) {
      case true:
        return new WorkspaceBack(WorkspaceSection.Overview);
      case false:
        return WorkspaceBack.HUB;
    }
  }

  back(origin: ManagementOrigin): WorkspaceBack {
    const page = this.page;
    switch (page.scope) {
      case WorkspacePageScope.Main:
        return WorkspaceBack.HUB;
      case WorkspacePageScope.Invitation:
        return this.invitationBack;
      case WorkspacePageScope.Identity:
        return WorkspaceBack.HUB.via(origin);
      case WorkspacePageScope.Vault:
        switch (WorkspaceLocation.current(WorkspaceRoute.Import).fromKeyring) {
          case true:
            return WorkspaceBack.HUB;
          case false:
            return WorkspaceBack.VAULT.via(origin);
        }
    }
  }
}
