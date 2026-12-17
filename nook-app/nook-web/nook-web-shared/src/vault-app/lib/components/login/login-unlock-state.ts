import {
  DeviceProtectionStatus,
  NookKeyringLocalAccessKind,
  NookKeyringSetupState,
  type NookLocalVaultEntry,
} from "$app-wasm";
import {
  KeyringDirectoryLoadKind,
  KeyringDirectorySelectionKind,
} from "$lib/components/devices-access/keyring-directory-view";
import { FirstRunStage } from "$lib/vault/state/ui.svelte";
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
    const directory = this.vault.keyringDirectory;
    if (
      directory.kind !== KeyringDirectoryLoadKind.Ready ||
      directory.view.keyrings.length !== 1 ||
      vaults.length !== 1
    )
      return "";
    const [keyring] = directory.view.keyrings;
    const [vault] = vaults;
    if (
      !vault ||
      keyring?.localAccess !== NookKeyringLocalAccessKind.CurrentBrowser
    )
      return "";
    return keyring.vaults.some((entry) => entry.storeId === vault.storeId)
      ? vault.storeId
      : "";
  }

  get unfinishedKeyring(): string {
    const vault = this.vault;
    const directory = vault.keyringDirectory;
    if (
      vault.localVaultPresent ||
      vault.localVaults.length ||
      directory.kind !== KeyringDirectoryLoadKind.Ready
    )
      return "";
    const [keyring] = directory.view.keyrings;
    return directory.view.keyrings.length === 1 &&
      keyring?.localAccess === NookKeyringLocalAccessKind.CurrentBrowser &&
      keyring.vaults.length === 0
      ? keyring.keyringId
      : "";
  }

  /** A staged device key is still free to adopt a cloud keyring. */
  get provisional(): boolean {
    const directory = this.vault.keyringDirectory;
    if (directory.kind !== KeyringDirectoryLoadKind.Ready) return false;
    const { selection, keyrings } = directory.view;
    if (
      selection.kind !== KeyringDirectorySelectionKind.Selected &&
      keyrings.length !== 1
    )
      return false;
    const selected =
      selection.kind === KeyringDirectorySelectionKind.Selected
        ? keyrings.find((entry) => entry.keyringId === selection.keyringId)
        : keyrings[0];
    return (
      selected?.localAccess === NookKeyringLocalAccessKind.CurrentBrowser &&
      selected.setupState === NookKeyringSetupState.Provisional
    );
  }

  /** A newly protected device can reach Storage before its first directory read. */
  get canReturnToWelcome(): boolean {
    const vault = this.vault;
    if (!vault.deviceProtectionReady || vault.isAuthenticated) return false;
    if (this.provisional) return true;
    const directory = vault.keyringDirectory;
    return (
      (vault.firstRun === FirstRunStage.Storage ||
        vault.firstRun === FirstRunStage.Welcome) &&
      !vault.localVaultPresent &&
      !vault.localVaults.length &&
      (directory.kind !== KeyringDirectoryLoadKind.Ready ||
        directory.view.keyrings.length === 0)
    );
  }

  get firstVaultConfirmed(): boolean {
    const snapshot = this.vault.keyringControl.snapshot;
    const keyring = this.unfinishedKeyring;
    return (
      this.vault.deviceProtectionReady &&
      Boolean(keyring) &&
      snapshot !== false &&
      snapshot.keyringId === keyring &&
      snapshot.standing === "member" &&
      snapshot.vaults.length === 0
    );
  }
}
