import {
  Depth,
  KeyringId,
  Lock,
  Recovery,
  Screen,
  Sheet,
  SyncStage,
  VaultId,
  type Keyring,
  type Pages,
  type Secret,
  type Vault,
} from './model'
import {
  firstSecret,
  keyringById,
  seedSecrets,
  vaultById,
  vaults,
} from './seed'

const noPages: Pages = { depth: Depth.Root }

/** One owner for a shell variant's state: the root screen and the full pages
 * pushed over it, the open sheet, the open keyring and vault, and the
 * simulated sync, recovery and lock states. */
export class Shell {
  readonly home: Screen
  root = $state<Screen>(Screen.Secrets)
  pages = $state<Pages>(noPages)
  sheet = $state<Sheet>(Sheet.Closed)

  keyringId = $state<KeyringId>(KeyringId.Personal)
  vaultId = $state<VaultId>(VaultId.Citadel)
  secret = $state<Secret>(firstSecret)
  query = $state('')
  secrets = $state<readonly Secret[]>([...seedSecrets])

  sync = $state<SyncStage>(SyncStage.LocalOnly)
  recovery = $state<Recovery>(Recovery.NotSaved)
  lock = $state<Lock>(Lock.Open)

  constructor(home: Screen) {
    this.home = home
    this.root = home
  }

  get screen(): Screen {
    return this.pages.depth === Depth.Page ? this.pages.screen : this.root
  }

  get atRoot(): boolean {
    return this.pages.depth === Depth.Root
  }

  get keyring(): Keyring {
    return keyringById[this.keyringId]
  }

  get vaults(): readonly Vault[] {
    return vaults.filter((vault) => vault.keyringId === this.keyringId)
  }

  get vault(): Vault {
    return vaultById[this.vaultId]
  }

  /** The open vault's secrets that match the search. */
  get visible(): readonly Secret[] {
    const query = this.query.trim().toLowerCase()
    return this.secrets.filter(
      (secret) =>
        secret.vaultId === this.vaultId &&
        (query === '' ||
          secret.name.toLowerCase().includes(query) ||
          secret.detail.toLowerCase().includes(query)),
    )
  }

  countIn(vaultId: VaultId): number {
    return this.secrets.filter((secret) => secret.vaultId === vaultId).length
  }

  countFor(keyringId: KeyringId): number {
    const ids = vaults
      .filter((vault) => vault.keyringId === keyringId)
      .map((vault) => vault.id)
    return this.secrets.filter((secret) => ids.includes(secret.vaultId)).length
  }

  vaultsFor(keyringId: KeyringId): number {
    return vaults.filter((vault) => vault.keyringId === keyringId).length
  }

  /** Switch tabs: the tab becomes the root and pushed pages close. */
  tab(screen: Screen): void {
    this.root = screen
    this.pages = noPages
    this.sheet = Sheet.Closed
  }

  open(screen: Screen): void {
    this.pages = { depth: Depth.Page, screen, under: this.pages }
    this.sheet = Sheet.Closed
  }

  back(): void {
    if (this.pages.depth === Depth.Page) this.pages = this.pages.under
  }

  show(sheet: Sheet): void {
    this.sheet = sheet
  }

  close(): void {
    this.sheet = Sheet.Closed
  }

  openSecret(secret: Secret): void {
    this.secret = secret
    this.open(Screen.Secret)
  }

  openVault(id: VaultId): void {
    this.vaultId = id
    this.query = ''
    this.open(Screen.Vault)
  }

  pickVault(id: VaultId): void {
    this.vaultId = id
    this.query = ''
  }

  switchKeyring(id: KeyringId): void {
    this.keyringId = id
    this.vaultId = keyringById[id].first
    this.query = ''
    this.tab(this.home)
  }

  add(secret: Secret): void {
    this.secrets = [secret, ...this.secrets]
    this.vaultId = secret.vaultId
    this.back()
  }

  advanceSync(): void {
    this.sync =
      this.sync === SyncStage.LocalOnly ? SyncStage.Cloud : SyncStage.Devices
  }

  lockNow(): void {
    this.sheet = Sheet.Closed
    this.lock = Lock.Locked
  }

  unlock(): void {
    this.lock = Lock.Open
  }

  saveRecovery(): void {
    this.recovery = Recovery.Saved
    this.back()
  }

  erase(): void {
    this.secrets = []
    this.sheet = Sheet.Closed
    this.root = Screen.Erased
    this.pages = noPages
  }

  reset(): void {
    this.secrets = [...seedSecrets]
    this.keyringId = KeyringId.Personal
    this.vaultId = VaultId.Citadel
    this.sync = SyncStage.LocalOnly
    this.recovery = Recovery.NotSaved
    this.tab(this.home)
  }
}
