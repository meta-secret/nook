import {
  DeviceProtectionStatus,
  NookIdentityLocalAccessKind,
  NookIdentitySetupState,
  type NookLocalVaultEntry,
} from "$app-wasm";
import {
  IdentityDirectoryLoadKind,
  IdentityDirectorySelectionKind,
} from "$lib/components/devices-access/identity-directory-view";
import type { VaultState } from "$lib/vault.svelte";

export enum LoginVaultEntryKind {
  Unavailable = "unavailable",
  Available = "available",
}

export type LoginVaultEntry =
  | { kind: LoginVaultEntryKind.Unavailable }
  | { kind: LoginVaultEntryKind.Available; entry: NookLocalVaultEntry };

/** Destinations that setup can resume without asking the user to choose a vault. */
export class GuidedSetupCatalog {
  constructor(private readonly vault: VaultState) {}

  get readingProtection(): boolean {
    const vault = this.vault;
    return (
      (vault.localVaultPresent || vault.localVaults.length === 1) &&
      vault.localVaults.length <= 1 &&
      (vault.deviceProtectionStatus === DeviceProtectionStatus.Loading ||
        vault.deviceProtectionStatus === DeviceProtectionStatus.Error)
    );
  }

  get protectionReadFailed(): boolean {
    return (
      this.readingProtection &&
      !this.vault.isInitializing &&
      (this.vault.deviceProtectionStatus === DeviceProtectionStatus.Error ||
        Boolean(this.vault.errorMsg))
    );
  }

  get onlyStore(): string {
    const vaults = this.vault.localVaults;
    const directory = this.vault.identityDirectory;
    if (
      directory.kind !== IdentityDirectoryLoadKind.Ready ||
      directory.view.identities.length !== 1 ||
      vaults.length !== 1
    )
      return "";
    const [identity] = directory.view.identities;
    const [vault] = vaults;
    if (
      !vault ||
      identity?.localAccess !== NookIdentityLocalAccessKind.CurrentBrowser
    )
      return "";
    return identity.vaults.some((entry) => entry.storeId === vault.storeId)
      ? vault.storeId
      : "";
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

  /** A staged device key is still free to adopt a cloud keyring. */
  get provisional(): boolean {
    const directory = this.vault.identityDirectory;
    if (directory.kind !== IdentityDirectoryLoadKind.Ready) return false;
    const { selection, identities } = directory.view;
    if (
      selection.kind !== IdentityDirectorySelectionKind.Selected &&
      identities.length !== 1
    )
      return false;
    const selected =
      selection.kind === IdentityDirectorySelectionKind.Selected
        ? identities.find((entry) => entry.identityId === selection.identityId)
        : identities[0];
    return (
      selected?.localAccess === NookIdentityLocalAccessKind.CurrentBrowser &&
      selected.setupState === NookIdentitySetupState.Provisional
    );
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
