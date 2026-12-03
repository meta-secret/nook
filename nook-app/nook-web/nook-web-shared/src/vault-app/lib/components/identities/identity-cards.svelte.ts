import { NookIdentitySetupState } from "$app-wasm";
import { untrack } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import { I18N_KEYS } from "../../../../generated/i18n-keys";
import type { VaultState } from "$lib/vault.svelte";
import { ActiveVaultKind } from "$lib/vault/state/provider.svelte";
import {
  IdentityDirectoryLoadKind,
  type IdentityDirectoryEntry,
} from "$lib/components/devices-access/identity-directory-view";
import { IdentityDirectoryLoader } from "./identity-directory-loader.svelte";
import {
  IdentityCardProjection,
  type IdentityCardSource,
  type IdentityLocalVault,
} from "./identity-card-model";

/**
 * The identity directory and this browser's vaults, projected into cards.
 * Construct it while a component initializes: it re-reads the directory and
 * the unlocked identity's control log whenever this browser's vaults change.
 */
export class IdentityCards {
  readonly loader: IdentityDirectoryLoader;

  constructor(private readonly vault: VaultState) {
    this.loader = new IdentityDirectoryLoader(vault);
    $effect(() => {
      void vault.hasManager;
      void vault.isAuthenticated;
      void vault.deviceProtectionStatus;
      void vault.localVaults.length;
      void vault.activeVault.kind;
      // Each projection of the identity log (a vault deleted everywhere, a
      // device approved or revoked) changes the cards: read them again.
      void vault.identityControl.view;
      void this.loader.reload();
    });
    // After adoption the keyring can be unlocked with no vault open.
    // Only read the existing log: a provisional key must not create one.
    $effect(() => {
      if (!(vault.isAuthenticated || vault.deviceProtectionReady)) return;
      void vault.localVaults.length;
      void untrack(() => vault.identityControl.loadSnapshot());
    });
    // The names of its vaults this browser does not hold, read from their
    // provider once the identity is unlocked and its log is read.
    $effect(() => {
      if (!(vault.isAuthenticated || vault.deviceProtectionReady)) return;
      if (vault.identityControl.snapshot === false) return;
      const held = new SvelteSet(
        vault.localVaults.map((entry) => entry.storeId),
      );
      void untrack(() => vault.identityControl.readAwayVaultNames(held));
    });
  }

  get localVaults(): IdentityLocalVault[] {
    const unnamedLabel = this.vault.t(I18N_KEYS.LoginVaultPickerUnnamed);
    return this.vault.localVaults.map((entry) => {
      const local: IdentityLocalVault = {
        storeId: entry.storeId,
        label: entry.display_label(unnamedLabel),
      };
      return local;
    });
  }

  /** The vaults the current identity's log lists. They show once the
   * identity is unlocked, with or without a vault open: a browser that just
   * joined holds none of them yet and opens them from these rows. */
  private get currentLogVaults(): string[] {
    const snapshot = this.vault.identityControl.snapshot;
    const unlocked =
      this.vault.isAuthenticated || this.vault.deviceProtectionReady;
    return unlocked && snapshot !== false
      ? snapshot.vaults.map((entry) => entry.storeId)
      : [];
  }

  /** A fresh device continues setup after unlock. In a directory with other
   * keys a pending join must stay selectable across locks and reloads. */
  private get workspaceEntries(): readonly IdentityDirectoryEntry[] {
    const state = this.loader.state;
    if (state.kind !== IdentityDirectoryLoadKind.Ready) return [];
    const entries = state.view.identities;
    if (
      entries.length === 1 &&
      entries[0]?.setupState === NookIdentitySetupState.Provisional &&
      !entries[0].pendingJoin &&
      this.vault.deviceProtectionReady &&
      !this.vault.localVaults.length
    )
      return [];
    return entries.map((entry) => {
      switch (entry.setupState) {
        case NookIdentitySetupState.Established:
          return entry;
        case NookIdentitySetupState.Provisional:
          return {
            ...entry,
            label: this.vault.t(
              entry.pendingJoin
                ? I18N_KEYS.WorkspacePendingJoin
                : I18N_KEYS.WorkspacePendingSetup,
            ),
          };
      }
    });
  }

  get projection(): IdentityCardProjection {
    const activeVault = this.vault.activeVault;
    const source: IdentityCardSource = {
      identities: this.workspaceEntries,
      localVaults: this.localVaults,
      currentLogVaults: this.currentLogVaults,
      awayVaultNames: this.vault.identityControl.awayVaultNames,
      openStoreId:
        activeVault.kind === ActiveVaultKind.Open ? activeVault.storeId : "",
      authenticated: this.vault.isAuthenticated,
      identityUnlocked:
        this.vault.isAuthenticated || this.vault.deviceProtectionReady,
    };
    return new IdentityCardProjection(source);
  }
}
