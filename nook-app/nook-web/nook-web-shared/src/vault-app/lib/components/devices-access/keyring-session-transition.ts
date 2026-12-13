import { KeyringDirectoryLoadKind } from "./keyring-directory-view";
import type { VaultState } from "$lib/vault.svelte";
import { set_vault_session_locked } from "$app-wasm";

/** Clears the vault state owned by the previously selected keyring. */
export class KeyringSessionTransition {
  constructor(private readonly vault: VaultState) {}

  clearPriorKeyring(): void {
    set_vault_session_locked(true);
    this.vault.clearUnlockedSession(false);
    // A cached directory names the previous selection. Its header and
    // memberships must not be projected with the new authentication state.
    this.vault.keyringDirectory = { kind: KeyringDirectoryLoadKind.Loading };
    this.vault.clearKeyringProviderSession();
    this.vault.localVaultPresent = false;
    this.vault.providersLoaded = false;
    // A vault panel left open beside the prior keyring's card closes too.
    this.vault.vaultPanelStoreId = "";
    // So does its keyring log: its vaults must not show on the next card.
    this.vault.keyringControl.forgetKeyring();
  }
}
