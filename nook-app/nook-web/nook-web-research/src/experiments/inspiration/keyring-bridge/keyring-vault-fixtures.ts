export const keyrings = [
  {
    id: 'idn_7c9d',
    label: 'Nora',
    description: 'Personal identity',
    devices: [
      {
        id: 'macbook',
        label: 'MacBook',
        installations: ['Chrome', 'Extension'],
      },
      { id: 'iphone', label: 'iPhone', installations: ['Nook'] },
      { id: 'home', label: 'Home computer', installations: ['Chrome'] },
    ],
  },
  {
    id: 'idn_a2e6',
    label: 'Northstar studio',
    description: 'Collective identity',
    devices: [
      { id: 'studio', label: 'Studio workstation', installations: ['Firefox'] },
      { id: 'studio-macbook', label: 'MacBook', installations: ['Chrome'] },
    ],
  },
  {
    id: 'idn_f014',
    label: 'Field notes',
    description: 'Personal identity',
    devices: [{ id: 'field-phone', label: 'iPhone', installations: ['Nook'] }],
  },
] as const

export const vaults = [
  {
    id: 'vlt_home',
    label: 'Home',
    description: 'Simple vault',
    itemCount: 48,
  },
  {
    id: 'vlt_northstar',
    label: 'Northstar archive',
    description: 'Sentinel vault',
    itemCount: 126,
  },
  {
    id: 'vlt_shared',
    label: 'Shared credentials',
    description: 'Sentinel vault',
    itemCount: 18,
  },
  {
    id: 'vlt_field',
    label: 'Field notebook',
    description: 'Simple vault',
    itemCount: 9,
  },
] as const

export const accessGrants = [
  {
    id: 'grant_nora_home',
    keyringId: 'idn_7c9d',
    vaultId: 'vlt_home',
    role: 'Owner',
  },
  {
    id: 'grant_nora_shared',
    keyringId: 'idn_7c9d',
    vaultId: 'vlt_shared',
    role: 'Member',
  },
  {
    id: 'grant_northstar_archive',
    keyringId: 'idn_a2e6',
    vaultId: 'vlt_northstar',
    role: 'Owner',
  },
  {
    id: 'grant_northstar_shared',
    keyringId: 'idn_a2e6',
    vaultId: 'vlt_shared',
    role: 'Member',
  },
  {
    id: 'grant_field_notebook',
    keyringId: 'idn_f014',
    vaultId: 'vlt_field',
    role: 'Owner',
  },
] as const

export type Keyring = (typeof keyrings)[number]

export type Vault = (typeof vaults)[number]

export type AccessGrant = (typeof accessGrants)[number]

/** Owns lookup over this research keyring and vault fixture catalog. */
type KeyringVaultFixturesContext = {
  readonly keyrings: typeof keyrings
  readonly vaults: typeof vaults
  readonly accessGrants: typeof accessGrants
}
class KeyringVaultFixtures {
  constructor(private readonly catalog: KeyringVaultFixturesContext) {}

  keyringById(id: string): Keyring {
    const keyring = this.catalog.keyrings.find(
      (candidate) => candidate.id === id,
    )
    if (keyring) return keyring
    throw new Error(`Unknown keyring fixture: ${id}`)
  }

  vaultById(id: string): Vault {
    const vault = this.catalog.vaults.find((candidate) => candidate.id === id)
    if (vault) return vault
    throw new Error(`Unknown vault fixture: ${id}`)
  }

  grantsForKeyring(keyringId: string): AccessGrant[] {
    return this.catalog.accessGrants.filter(
      (grant) => grant.keyringId === keyringId,
    )
  }
}

const keyringVaultFixturesContext: KeyringVaultFixturesContext = {
  keyrings,
  vaults,
  accessGrants,
}

export const keyringVaultFixtures = new KeyringVaultFixtures(
  keyringVaultFixturesContext,
)
