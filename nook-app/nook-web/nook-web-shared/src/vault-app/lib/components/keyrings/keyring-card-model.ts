import type { WorkspaceSection } from "$lib/vault/state/ui.svelte";
import {
  DeviceAccessProtectionKind,
  NookKeyringLocalAccessKind,
  type ProviderVaultName,
} from "$app-wasm";
import type { KeyringDirectoryEntry } from "$lib/components/devices-access/keyring-directory-view";

/** What a keyring card says about its session on this browser. */
export enum KeyringCardStatus {
  /** The current keyring with an open vault session. */
  Unlocked = "unlocked",
  /** The current keyring; opening one of its vaults unlocks it. */
  Locked = "locked",
  /** Stored on this browser but not the active keyring. */
  Inactive = "inactive",
  /** Known from another installation; it cannot be used here. */
  Elsewhere = "elsewhere",
}

export enum KeyringKeyKind {
  None = "none",
  Passkey = "passkey",
  WordPin = "word-pin",
}

export enum KeyringVaultRowState {
  /** The vault this session has open. */
  Open = "open",
  /** A vault on this browser that can be opened or switched to. */
  Available = "available",
  /** Stored on this browser for a keyring that is not the one in use
   * here; using that keyring opens it. */
  Dormant = "dormant",
  /** Known for this keyring but not stored on this browser. */
  Unavailable = "unavailable",
}

export type KeyringVaultRow = {
  readonly storeId: string;
  readonly label: string;
  readonly state: KeyringVaultRowState;
};

export type KeyringCardView = {
  readonly keyringId: string;
  readonly label: string;
  readonly monogram: string;
  readonly fingerprint: readonly string[];
  readonly setupState: KeyringDirectoryEntry["setupState"];
  readonly keyCount: number;
  readonly keyKind: KeyringKeyKind;
  readonly status: KeyringCardStatus;
  readonly current: boolean;
  readonly vaults: readonly KeyringVaultRow[];
};

/** A keyring card action (Unlock, Manage) with the vault it opens on this
 * browser ("" when it opens none), so a locked keyring can be unlocked. */
export type KeyringVaultTarget = {
  readonly keyringId: string;
  readonly storeId: string;
};

/** One of a keyring's pages, opened from Manage on its card. */
export type KeyringSectionTarget = KeyringVaultTarget & {
  readonly section: WorkspaceSection;
};

export type KeyringLocalVault = {
  readonly storeId: string;
  readonly label: string;
};

export type KeyringCardSource = {
  readonly keyrings: readonly KeyringDirectoryEntry[];
  readonly localVaults: readonly KeyringLocalVault[];
  /** Store ids the current keyring's control log lists, stored here or
   * not; empty until the log is read. */
  readonly currentLogVaults: readonly string[];
  /** Names read for those of them this browser does not hold. */
  readonly awayVaultNames: ReadonlyMap<string, ProviderVaultName>;
  /** The open vault's store id, or empty when no vault session is open. */
  readonly openStoreId: string;
  readonly authenticated: boolean;
  /** This device's key is unlocked for the current keyring, with or
   * without a vault open. */
  readonly keyringUnlocked: boolean;
};

export type KeyringTotals = {
  readonly keyrings: number;
  readonly keys: number;
  readonly vaults: number;
  readonly unlocked: number;
};

type VaultRowStateRequest = {
  readonly storeId: string;
  /** Stored on this browser. */
  readonly local: boolean;
  /** Its keyring is the one in use here, or none is in use. */
  readonly active: boolean;
};

type KeyringVaultRowsRequest = {
  readonly entry: KeyringDirectoryEntry;
  readonly current: boolean;
};

type KeyringVaultOwnership = {
  readonly storeId: string;
  readonly keyringId: string;
};

/**
 * Project the keyring directory and local vault catalog into cards. Every
 * vault belongs to exactly one keyring: the keyring with a verified access
 * record for it (the current keyring first when several claim it). A local
 * vault no keyring has opened yet belongs to the keyring in use here, or,
 * with none in use, to the first keyring stored on this browser, so every
 * vault on this browser sits on a card.
 */
export class KeyringCardProjection {
  private readonly owners: ReadonlyMap<string, string>;

  constructor(private readonly source: KeyringCardSource) {
    this.owners = this.vaultOwners();
  }

  private keyKind(entry: KeyringDirectoryEntry): KeyringKeyKind {
    for (const member of entry.members) {
      switch (member.localProtection) {
        case DeviceAccessProtectionKind.PasskeyStandard:
        case DeviceAccessProtectionKind.PasskeyAntiHacker:
          return KeyringKeyKind.Passkey;
        case DeviceAccessProtectionKind.WordPin:
          return KeyringKeyKind.WordPin;
        case DeviceAccessProtectionKind.Missing:
        case DeviceAccessProtectionKind.CompanionSession:
          break;
      }
    }
    return KeyringKeyKind.None;
  }

  private vaultOwners(): Map<string, string> {
    const owners = new Map<string, string>();
    const isCurrent = (entry: KeyringDirectoryEntry): boolean =>
      entry.localAccess === NookKeyringLocalAccessKind.CurrentBrowser;
    const ordered = [
      ...this.source.keyrings.filter(isCurrent),
      ...this.source.keyrings.filter((entry) => !isCurrent(entry)),
    ];
    for (const entry of ordered) {
      const storeIds = [
        ...entry.vaults.map((vault) => vault.storeId),
        ...(isCurrent(entry) ? this.source.currentLogVaults : []),
      ];
      for (const storeId of storeIds) {
        if (!owners.has(storeId)) owners.set(storeId, entry.keyringId);
      }
    }
    for (const entry of ordered) {
      if (entry.keyringId !== this.adopterId) continue;
      for (const vault of this.source.localVaults) {
        if (!owners.has(vault.storeId)) {
          owners.set(vault.storeId, entry.keyringId);
        }
      }
    }
    return owners;
  }

  /** The keyring that takes local vaults no keyring has a record for:
   * the one in use here, else the first one stored on this browser. */
  private get adopterId(): string {
    const current = this.source.keyrings.find(
      (entry) =>
        entry.localAccess === NookKeyringLocalAccessKind.CurrentBrowser,
    );
    if (current) return current.keyringId;
    const stored = this.source.keyrings.find(
      (entry) => entry.localAccess === NookKeyringLocalAccessKind.ThisBrowser,
    );
    return stored ? stored.keyringId : "";
  }

  private get hasCurrentKeyring(): boolean {
    return this.source.keyrings.some(
      (entry) =>
        entry.localAccess === NookKeyringLocalAccessKind.CurrentBrowser,
    );
  }

  private owns(request: KeyringVaultOwnership): boolean {
    return this.owners.get(request.storeId) === request.keyringId;
  }

  /** The keyring this browser uses leads; the others keep their order. */
  get cards(): KeyringCardView[] {
    const cards = this.source.keyrings.map((entry) => this.card(entry));
    return [
      ...cards.filter((card) => card.current),
      ...cards.filter((card) => !card.current),
    ];
  }

  /** Store ids the keyring in use here owns, as its card lists them;
   * empty while no keyring is in use. */
  get currentStoreIds(): ReadonlySet<string> {
    const current = this.cards.find((card) => card.current);
    return new Set(current ? current.vaults.map((row) => row.storeId) : []);
  }

  /** Local vaults no card lists: only when no keyring is stored on this
   * browser to hold them. They still open from their own row. */
  get unlistedVaults(): KeyringLocalVault[] {
    const listed = new Set(
      this.cards.flatMap((card) => card.vaults.map((row) => row.storeId)),
    );
    return this.source.localVaults.filter(
      (vault) => !listed.has(vault.storeId),
    );
  }

  get totals(): KeyringTotals {
    const cards = this.cards;
    let keys = 0;
    let vaults = 0;
    let unlocked = 0;
    for (const card of cards) {
      keys += card.keyCount;
      vaults += card.vaults.length;
      if (card.status === KeyringCardStatus.Unlocked) unlocked += 1;
    }
    return { keyrings: cards.length, keys, vaults, unlocked };
  }

  private status(entry: KeyringDirectoryEntry): KeyringCardStatus {
    switch (entry.localAccess) {
      case NookKeyringLocalAccessKind.CurrentBrowser:
        return this.source.keyringUnlocked
          ? KeyringCardStatus.Unlocked
          : KeyringCardStatus.Locked;
      case NookKeyringLocalAccessKind.ThisBrowser:
        return KeyringCardStatus.Inactive;
      case NookKeyringLocalAccessKind.OtherInstallation:
        return KeyringCardStatus.Elsewhere;
    }
  }

  private vaultRows({
    entry,
    current,
  }: KeyringVaultRowsRequest): KeyringVaultRow[] {
    const local = new Map(
      this.source.localVaults.map((vault) => [vault.storeId, vault.label]),
    );
    const rows: KeyringVaultRow[] = [];
    const seen = new Set<string>();
    for (const vault of entry.vaults) {
      seen.add(vault.storeId);
      const ownership: KeyringVaultOwnership = {
        storeId: vault.storeId,
        keyringId: entry.keyringId,
      };
      if (!this.owns(ownership)) continue;
      const localLabel = local.get(vault.storeId);
      const label = localLabel ? localLabel : vault.label;
      // With no keyring current here (its key was lost), a vault stored on
      // this browser still opens: unlocking it is how the key is recovered.
      const stateRequest: VaultRowStateRequest = {
        storeId: vault.storeId,
        local: local.has(vault.storeId),
        active: current || !this.hasCurrentKeyring,
      };
      const row: KeyringVaultRow = {
        storeId: vault.storeId,
        label,
        state: this.vaultState(stateRequest),
      };
      rows.push(row);
    }
    // The current keyring's log also lists vaults this browser never
    // recorded access to, or no longer stores.
    if (entry.localAccess === NookKeyringLocalAccessKind.CurrentBrowser) {
      for (const storeId of this.source.currentLogVaults) {
        if (seen.has(storeId)) continue;
        seen.add(storeId);
        const ownership: KeyringVaultOwnership = {
          storeId,
          keyringId: entry.keyringId,
        };
        if (!this.owns(ownership)) continue;
        const localLabel = local.get(storeId);
        const stateRequest: VaultRowStateRequest = {
          storeId,
          local: local.has(storeId),
          active: current || !this.hasCurrentKeyring,
        };
        const row: KeyringVaultRow = {
          storeId,
          // Names live inside the vault: one never stored here shows the name
          // read from its provider, or its id until then.
          label: localLabel ? localLabel : this.awayLabel(storeId),
          state: this.vaultState(stateRequest),
        };
        rows.push(row);
      }
    }
    // The adopting keyring also owns local vaults that no keyring has a
    // verified access record for yet (created here, not opened since).
    if (entry.keyringId === this.adopterId) {
      for (const vault of this.source.localVaults) {
        if (seen.has(vault.storeId)) continue;
        const ownership: KeyringVaultOwnership = {
          storeId: vault.storeId,
          keyringId: entry.keyringId,
        };
        if (!this.owns(ownership)) continue;
        const stateRequest: VaultRowStateRequest = {
          storeId: vault.storeId,
          local: true,
          active: current || !this.hasCurrentKeyring,
        };
        const row: KeyringVaultRow = {
          storeId: vault.storeId,
          label: vault.label,
          state: this.vaultState(stateRequest),
        };
        rows.push(row);
      }
    }
    return rows;
  }

  private awayLabel(storeId: string): string {
    const name = this.source.awayVaultNames.get(storeId);
    return name?.state === "named" ? name.name : storeId;
  }

  private vaultState({
    storeId,
    local,
    active,
  }: VaultRowStateRequest): KeyringVaultRowState {
    // The vault open in this session is on this browser, even before its
    // first local save lists it in the catalog: one just opened from the
    // sync provider must not still offer to open it from there.
    const open =
      this.source.authenticated && storeId === this.source.openStoreId;
    if (active && open) return KeyringVaultRowState.Open;
    if (!local) return KeyringVaultRowState.Unavailable;
    if (!active) return KeyringVaultRowState.Dormant;
    return KeyringVaultRowState.Available;
  }

  private card(entry: KeyringDirectoryEntry): KeyringCardView {
    const current =
      entry.localAccess === NookKeyringLocalAccessKind.CurrentBrowser;
    const label = entry.label.trim();
    const rowsRequest: KeyringVaultRowsRequest = { entry, current };
    return {
      keyringId: entry.keyringId,
      label,
      monogram: (label.length > 0 ? label.charAt(0) : "?").toUpperCase(),
      fingerprint: entry.words,
      setupState: entry.setupState,
      keyCount: entry.members.length,
      keyKind: this.keyKind(entry),
      status: this.status(entry),
      current,
      vaults: this.vaultRows(rowsRequest),
    };
  }
}

export enum VaultSetupHostKind {
  /** Waiting for the keyring directory before placing the setup. */
  Pending = "pending",
  /** No keyring yet: the "Your first keyring" card holds the setup. */
  Draft = "draft",
  /** The current keyring's card holds the setup. */
  Card = "card",
}

/**
 * Where the first-vault setup lives. It is fixed once placed, so creating
 * keys mid-setup (which adds a keyring) never remounts the wizard.
 */
export type VaultSetupHost =
  | { readonly kind: VaultSetupHostKind.Pending }
  | { readonly kind: VaultSetupHostKind.Draft }
  | {
      readonly kind: VaultSetupHostKind.Card;
      readonly keyringId: string;
    };
