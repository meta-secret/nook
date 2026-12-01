import { NookIdentityLocalAccessKind } from "$app-wasm";
import { IdentityDirectoryLoadKind } from "$lib/components/devices-access/identity-directory-view";
import type { VaultState } from "$lib/vault.svelte";

/** Destinations that setup can resume without asking the user to choose a vault. */
export class GuidedSetupCatalog {
  constructor(private readonly vault: VaultState) {}

  get onlyStore(): string {
    const vaults = this.vault.localVaults;
    const directory = this.vault.identityDirectory;
    if (
      directory.kind === IdentityDirectoryLoadKind.Ready &&
      directory.view.identities.length > 1
    )
      return "";
    return vaults.length === 1 ? vaults[0]?.storeId || "" : "";
  }

  get unfinishedIdentity(): string {
    const vault = this.vault;
    const directory = vault.identityDirectory;
    if (
      vault.localVaultPresent ||
      vault.localVaults.length ||
      directory.kind !== IdentityDirectoryLoadKind.Ready
    )
      return "";
    const [identity] = directory.view.identities;
    return directory.view.identities.length === 1 &&
      identity?.localAccess === NookIdentityLocalAccessKind.CurrentBrowser &&
      identity.vaults.length === 0
      ? identity.identityId
      : "";
  }

  get firstVaultConfirmed(): boolean {
    const snapshot = this.vault.identityControl.snapshot;
    const identity = this.unfinishedIdentity;
    return (
      this.vault.deviceProtectionReady &&
      Boolean(identity) &&
      snapshot !== false &&
      snapshot.identityId === identity &&
      snapshot.standing === "member" &&
      snapshot.vaults.length === 0
    );
  }
}
