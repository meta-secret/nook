import { configured_vault_application_supports_extension } from "$app-wasm";
import type { VaultState } from "$lib/vault.svelte";
import { I18N_KEYS } from "../../../generated/i18n-keys";
import {
  ExtensionSetupOfferKind,
  type ExtensionSetupOffer,
  extensionSetupBrowser,
} from "$lib/app/extension-setup";

/** Named values required by `ExtensionSetupOfferModel`. */
export type ExtensionSetupOfferSource = {
  readonly vault: VaultState;
  /** This application ships the browser extension. */
  readonly supported: boolean;
};

/**
 * The open vault's offer to set up the browser extension. It stays hidden
 * where the application does not support the extension or no vault is open,
 * and follows the extension appearing or leaving while the page is open.
 */
export class ExtensionSetupOfferModel {
  offer = $state<ExtensionSetupOffer>({ kind: ExtensionSetupOfferKind.Hidden });
  /** The extension in this browser whether or not a vault is open: the
   * keyring's checklist offers it from the card. */
  browser = $state<ExtensionSetupOffer>({
    kind: ExtensionSetupOfferKind.Hidden,
  });

  private readonly vault: VaultState;
  private readonly supported: boolean;

  constructor({ vault, supported }: ExtensionSetupOfferSource) {
    this.vault = vault;
    this.supported = supported;
  }

  refresh(): void {
    // Runs inside an effect: it writes both offers and reads neither back,
    // or the effect would depend on its own writes.
    const browser: ExtensionSetupOffer = this.supported
      ? extensionSetupBrowser.loadExtensionSetupOffer()
      : { kind: ExtensionSetupOfferKind.Hidden };
    this.browser = browser;
    this.offer = this.vault.isAuthenticated
      ? browser
      : { kind: ExtensionSetupOfferKind.Hidden };
  }

  /** Refresh now and whenever the extension's presence changes; returns the
   * cleanup. */
  follow(): () => void {
    this.refresh();
    return extensionSetupBrowser.observeExtensionSetupChanges(() =>
      this.refresh(),
    );
  }

  /** Show the connected extension's side panel beside this vault, or say
   * why it did not open. */
  async openSidePanel(): Promise<void> {
    await showExtensionSidePanel(this.vault);
  }
}

/** Show the installed extension's side panel in this window, where it
 * connects and unlocks, or say why it did not open. */
export async function showExtensionSidePanel(vault: VaultState): Promise<void> {
  if (await extensionSetupBrowser.openExtensionSidePanel()) return;
  vault.errorMsg = vault.t(I18N_KEYS.ExtensionSetupVaultPanelFailed);
}

/** The extension in this browser for a component that offers it before any
 * vault is open: read at once, then followed while the component is mounted. */
export function followBrowserExtension(
  vault: VaultState,
): ExtensionSetupOfferModel {
  const source: ExtensionSetupOfferSource = {
    vault,
    supported: configured_vault_application_supports_extension(),
  };
  const model = new ExtensionSetupOfferModel(source);
  model.refresh();
  $effect(() => model.follow());
  return model;
}
