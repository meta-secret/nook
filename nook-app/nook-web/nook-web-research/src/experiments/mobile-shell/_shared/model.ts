/** The mobile shell's places. Root screens sit under a tab or are a variant's
 * home; every other screen is a full page pushed on top with a Back box. */
export enum Screen {
  Secrets = 'secrets',
  Vaults = 'vaults',
  Vault = 'vault',
  Sync = 'sync',
  Keys = 'keys',
  More = 'more',
  AddSecret = 'add-secret',
  Secret = 'secret',
  Recovery = 'recovery',
  Erased = 'erased',
}

/** The bottom sheet over the current screen. */
export enum Sheet {
  Closed = 'closed',
  Keyrings = 'keyrings',
  Delete = 'delete',
  Import = 'import',
  VaultMenu = 'vault-menu',
}

/** How far this keyring's data has travelled beyond this browser. */
export enum SyncStage {
  LocalOnly = 'local-only',
  Cloud = 'cloud',
  Devices = 'devices',
}

export enum Recovery {
  NotSaved = 'not-saved',
  Saved = 'saved',
}

export enum Lock {
  Open = 'open',
  Locked = 'locked',
}

export enum SecretKind {
  Login = 'login',
  SshKey = 'ssh-key',
  ApiKey = 'api-key',
  Note = 'note',
}

export enum KeyringId {
  Personal = 'personal',
  Family = 'family',
}

export enum VaultId {
  Citadel = 'citadel',
  Work = 'work',
  Home = 'home',
}

/** Whether full pages sit over the root screen: a trail of pages, each
 * remembering the one under it, so Back always has an explicit place. */
export enum Depth {
  Root = 'root',
  Page = 'page',
}

export type Pages =
  | { readonly depth: Depth.Root }
  | {
      readonly depth: Depth.Page
      readonly screen: Screen
      readonly under: Pages
    }

export type Keyring = {
  readonly id: KeyringId
  readonly name: string
  readonly words: string
  /** The vault a keyring opens on. */
  readonly first: VaultId
}

export type Vault = {
  readonly id: VaultId
  readonly keyringId: KeyringId
  readonly name: string
}

export type Secret = {
  readonly id: string
  readonly vaultId: VaultId
  readonly kind: SecretKind
  readonly name: string
  readonly detail: string
}
