import { I18N_KEYS } from "../../../generated/i18n-keys";
import {
  LoginSetupKind,
  LoginVaultSelectionKind,
  ActiveVaultKind,
} from "$lib/vault/state/provider.svelte";
import { WorkspaceSection } from "$lib/vault/state/ui.svelte";
import type { VaultState } from "$lib/vault.svelte";
import {
  ProviderAddReturns,
  ProviderAddStep,
  type ProviderAddProgress,
} from "$lib/vault/provider-add-return";

/** A keyring a provider's listing added beside the one in use. */
export type AddedKeyring = {
  readonly identityId: string;
  /** Its name, or its three words. */
  readonly label: string;
};

/**
 * The pages of an identity unlocked while none of its vaults is open: its
 * overview beside its card on the hub, and its Sync, Devices, Add a device,
 * Keys and Settings pages. They act on the identity's own log, so they need
 * its app key, not a vault.
 */
export class IdentityPages {
  constructor(private readonly vault: VaultState) {}

  /** Confirm the card's vault before navigating to cloud setup or import. */
  async selectCardVault(storeId: string): Promise<boolean> {
    const vault = this.vault;
    const epoch = vault.sessionEpoch;
    if (
      vault.isAuthenticated ||
      !vault.deviceProtectionReady ||
      vault.isVerifying
    )
      return false;
    return (
      (await vault.chooseLoginVault(storeId)) &&
      vault.sessionEpoch === epoch &&
      vault.localVaultPresent &&
      vault.deviceProtectionReady &&
      !vault.isAuthenticated &&
      vault.selectedLoginVault.kind === LoginVaultSelectionKind.Selected &&
      vault.selectedLoginVault.storeId === storeId &&
      vault.activeVault.kind === ActiveVaultKind.Open &&
      vault.activeVault.storeId === storeId
    );
  }

  /** The pages that open without a vault. */
  private static readonly sections: readonly WorkspaceSection[] = [
    WorkspaceSection.Sync,
    WorkspaceSection.Devices,
    WorkspaceSection.AddDevice,
    WorkspaceSection.Keys,
    WorkspaceSection.Settings,
  ];

  /** One of the pages is open, in place of the hub, for the unlocked
   * identity; with a vault open, the workspace has its own. */
  get pageShown(): boolean {
    const vault = this.vault;
    return (
      vault.deviceProtectionReady &&
      !vault.isAuthenticated &&
      IdentityPages.sections.includes(vault.identityPage)
    );
  }

  /** Open a page or the overview; Identities leaves for the hub. */
  show(section: WorkspaceSection): void {
    if (section === WorkspaceSection.AddDevice)
      this.vault.deviceInviteOrigin =
        this.vault.identityPage === WorkspaceSection.Identities
          ? WorkspaceSection.Identities
          : WorkspaceSection.Overview;
    this.vault.identityPage = section;
  }

  /** A page chosen from the card or its checklist: Sync opens to add a
   * provider, as "Add a sync provider" asks. */
  manage(section: WorkspaceSection): void {
    if (section === WorkspaceSection.Sync) this.addSyncProvider();
    else this.show(section);
  }

  /** Add a provider from the overview or a checklist: once one is added,
   * the overview shows again. */
  addSyncProvider(): void {
    const vault = this.vault;
    vault.providerAddReturn = ProviderAddReturns.back(vault.providers.length);
    vault.beginAddProvider();
    this.show(WorkspaceSection.Sync);
  }

  /** The add flow closed: back to the overview when it added a provider. */
  followProviderAdd(): void {
    const vault = this.vault;
    const progress: ProviderAddProgress = {
      pending: vault.providerAddReturn,
      addOpen: vault.addProviderOpen,
      providers: vault.providers.length,
    };
    switch (ProviderAddReturns.step(progress)) {
      case ProviderAddStep.Wait:
        return;
      case ProviderAddStep.ReturnBack:
        vault.providerAddReturn = ProviderAddReturns.STAY;
        this.show(WorkspaceSection.Overview);
        return;
      case ProviderAddStep.Drop:
        vault.providerAddReturn = ProviderAddReturns.STAY;
        return;
    }
  }

  /** An invitation returns to its entry point. Management returns to the
   * overview, dropping any unfinished provider setup. */
  back(): void {
    const vault = this.vault;
    vault.providerAddReturn = ProviderAddReturns.STAY;
    if (
      vault.addProviderOpen ||
      vault.loginSetup.kind === LoginSetupKind.Active
    ) {
      vault.cancelProviderSetup();
      vault.cancelAddProvider();
    }
    this.show(
      vault.identityPage === WorkspaceSection.AddDevice
        ? vault.deviceInviteOrigin
        : WorkspaceSection.Overview,
    );
  }

  /** Save the provider just set up, then copy the identity's log to every
   * provider it is kept on; a fresh identity gets its log here, as it is
   * now in use. Setup then ends on the identity's card, with a line saying
   * it is set up and synced; a vault it holds that this browser does not
   * opens its panel there, so Open is the next step. With none being set
   * up, only the copy runs. */
  async connectProvider(): Promise<void> {
    const vault = this.vault;
    const adding = vault.loginSetup.kind === LoginSetupKind.Active;
    if (adding) {
      const saved = await vault.ensureProviderSaved();
      if (saved.isErr()) {
        vault.errorMsg = vault.t(saved.error.translationKey);
        return;
      }
    }
    const ensured = await vault.identityControl.refresh();
    if (ensured.isErr()) {
      vault.errorMsg = vault.t(ensured.error.translationKey);
      return;
    }
    if (!(await this.synced()) || !adding) return;
    this.show(WorkspaceSection.Identities);
    const snapshot = vault.identityControl.snapshot;
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.ProviderIdentitiesSetUpHere,
      replacements: {
        identity:
          snapshot === false || !snapshot.identityLabel
            ? vault.t(I18N_KEYS.WorkspaceIdentityFallback)
            : snapshot.identityLabel,
      },
    };
    vault.showSuccess(vault.t(request));
    const away = vault.identityControl.grantedVaultElsewhere();
    if (away !== false) vault.vaultPanelStoreId = away.storeId;
  }

  /** A keyring the provider's listing offered was added beside the one in
   * use, which stays selected. The provider being set up is saved for the
   * added keyring, so the same sign-in serves it; nothing is saved or synced
   * for the keyring in use. The hub then shows the added keyring's card,
   * with a line saying it is here, or why its provider was not saved. */
  async keyringAddedBeside(added: AddedKeyring): Promise<void> {
    const vault = this.vault;
    const saved = await vault.saveProviderForAddedIdentity(added.identityId);
    vault.cancelProviderSetup();
    vault.cancelAddProvider();
    if (vault.isAuthenticated) vault.openSection(WorkspaceSection.Identities);
    else this.show(WorkspaceSection.Identities);
    if (saved.isErr()) {
      vault.errorMsg = vault.t(saved.error.translationKey);
      return;
    }
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.ProviderIdentitiesAddedHere,
      replacements: { identity: added.label },
    };
    vault.showSuccess(vault.t(request));
  }

  async removeProvider(id: string): Promise<void> {
    const vault = this.vault;
    const removed = await vault.removeProvider(id);
    if (removed.isErr()) vault.errorMsg = vault.t(removed.error.translationKey);
  }

  async syncLog(): Promise<void> {
    await this.synced();
  }

  /** Copy the identity's log to its providers; a failure says why. */
  private async synced(): Promise<boolean> {
    const vault = this.vault;
    const mounted = await vault.identityControl.syncWithMounts();
    if (mounted.isOk()) return true;
    vault.errorMsg = vault.t(mounted.error.translationKey);
    return false;
  }
}
