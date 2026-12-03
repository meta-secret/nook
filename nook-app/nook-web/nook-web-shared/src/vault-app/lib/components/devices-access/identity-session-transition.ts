import { IdentityDirectoryLoadKind } from "./identity-directory-view";
import type { VaultState } from "$lib/vault.svelte";
import { set_vault_session_locked } from "$app-wasm";

/** Clears the vault state owned by the previously selected identity. */
export class IdentitySessionTransition {
  constructor(private readonly vault: VaultState) {}

  clearPriorIdentity(): void {
    set_vault_session_locked(true);
    this.vault.clearUnlockedSession(false);
    // A cached directory names the previous selection. Its header and
    // memberships must not be projected with the new authentication state.
    this.vault.identityDirectory = { kind: IdentityDirectoryLoadKind.Loading };
    this.vault.clearIdentityProviderSession();
    this.vault.localVaultPresent = false;
    this.vault.providersLoaded = false;
    // A vault panel left open beside the prior identity's card closes too.
    this.vault.vaultPanelStoreId = "";
    // So does its keyring log: its vaults must not show on the next card.
    this.vault.identityControl.forgetIdentity();
  }
}
