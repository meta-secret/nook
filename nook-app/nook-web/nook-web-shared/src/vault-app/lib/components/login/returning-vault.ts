import { NookKeyringLocalAccessKind, NookKeyringSetupState } from "$app-wasm";
import { KeyringDirectoryLoadKind } from "$lib/components/devices-access/keyring-directory-view";
import {
  WorkspacePath,
  WorkspaceRoute,
  WorkspaceRouteLookupKind,
} from "$lib/app/workspace-route";
import { MobileViewport } from "$lib/components/mobile-shell/mobile-shell.svelte";
import {
  UnlockPageKind,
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
  private readonly viewport = new MobileViewport();

  constructor(private readonly vault: VaultState) {}

  /** Recovery, remote grants and pending joins keep their existing card actions. */
  private get localOnly(): boolean {
    const vault = this.vault;
    const directory = vault.keyringDirectory;
    if (directory.kind !== KeyringDirectoryLoadKind.Ready) return true;
    const held = new Set(vault.localVaults.map((entry) => entry.storeId));
    if (vault.vaultPanelStoreId && !held.has(vault.vaultPanelStoreId))
      return false;
    for (const entry of directory.view.keyrings) {
      if (
        entry.pendingJoin ||
        entry.setupState === NookKeyringSetupState.Provisional ||
        entry.localAccess === NookKeyringLocalAccessKind.OtherInstallation ||
        entry.vaults.some((row) => !held.has(row.storeId))
      )
        return false;
    }
    const snapshot = vault.keyringControl.snapshot;
    return (
      !vault.deviceProtectionReady ||
      snapshot === false ||
      snapshot.vaults.every((row) => held.has(row.storeId))
    );
  }

  destination(storeId: string): ReturningVaultDestination {
    const current = new WorkspacePath(window.location.pathname).route;
    const route =
      current.kind === WorkspaceRouteLookupKind.Workspace
        ? this.vault.unlockReturn.routeFrom(current.route)
        : WorkspaceRoute.Vault;
    const destination: UnlockDestination = {
      storeId,
      page: { kind: UnlockPageKind.Route, route },
    };
    return new ReturningVaultDestination(destination);
  }

  get home(): boolean {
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
      this.localOnly &&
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
