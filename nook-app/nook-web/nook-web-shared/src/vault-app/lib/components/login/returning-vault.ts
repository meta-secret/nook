import { NookKeyringLocalAccessKind, NookKeyringSetupState } from "$app-wasm";
import { KeyringDirectoryLoadKind } from "$lib/components/devices-access/keyring-directory-view";
import {
  WorkspacePath,
  WorkspaceRoute,
  WorkspaceRouteLookupKind,
} from "$lib/app/workspace-route";
import { MobileViewport } from "$lib/components/mobile-shell/mobile-shell.svelte";
import {
  type UnlockDestination,
  type UnlockPage,
} from "$lib/components/keyrings/card-unlock";
import {
  ActiveVaultKind,
  LoginVaultSelectionKind,
} from "$lib/vault/state/provider.svelte";
import { WorkspaceSection, FirstRunStage } from "$lib/vault/state/ui.svelte";
import type { VaultState } from "$lib/vault.svelte";

/** Preserve explicit vault intent across a device prompt, even on resize. */
export class ReturningVaultDestination implements UnlockDestination {
  readonly page: UnlockPage;

  readonly storeId: string;
  constructor(destination: UnlockDestination) {
    this.storeId = destination.storeId;
    this.page = destination.page;
  }
}

export class ReturningVault {
  readonly viewport = new MobileViewport();

  constructor(readonly vault: VaultState) {}

  /** Only the active join or an explicit cloud target owns the page.
   * Other keyrings and grants remain reachable through Manage all. */
  private get localTarget(): boolean {
    const vault = this.vault;
    if (
      vault.vaultPanelStoreId &&
      !vault.localVaults.some((row) => row.storeId === vault.vaultPanelStoreId)
    )
      return false;
    const active = this.current;
    return (
      !active?.pendingJoin &&
      active?.setupState !== NookKeyringSetupState.Provisional
    );
  }

  get current() {
    const directory = this.vault.keyringDirectory;
    if (directory.kind !== KeyringDirectoryLoadKind.Ready) return;
    return directory.view.keyrings.find(
      (entry) =>
        entry.localAccess === NookKeyringLocalAccessKind.CurrentBrowser,
    );
  }

  get provisionalKeyring(): string {
    const current = this.current;
    return current?.setupState === NookKeyringSetupState.Provisional &&
      !current.pendingJoin
      ? current.keyringId
      : "";
  }

  get home(): boolean {
    return this.homeRoute && this.localTarget;
  }

  get homeRoute(): boolean {
    const vault = this.vault;
    if (
      !this.viewport.compact ||
      vault.firstRun !== FirstRunStage.Off ||
      vault.helpOpen ||
      vault.accessCheckOpen ||
      (vault.workspaceSection !== WorkspaceSection.Vault &&
        vault.workspaceSection !== WorkspaceSection.Keyrings)
    )
      return false;
    const current = new WorkspacePath(window.location.pathname).route;
    return (
      current.kind === WorkspaceRouteLookupKind.Workspace &&
      (current.route === WorkspaceRoute.Vault ||
        current.route === WorkspaceRoute.Keyrings)
    );
  }

  get selectedStoreId(): string {
    const vault = this.vault;
    if (vault.vaultPanelStoreId) return vault.vaultPanelStoreId;
    if (vault.selectedLoginVault.kind === LoginVaultSelectionKind.Selected)
      return vault.selectedLoginVault.storeId;
    return vault.activeVault.kind === ActiveVaultKind.Open
      ? vault.activeVault.storeId
      : "";
  }
}
