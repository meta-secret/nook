import {
  FileText,
  Globe,
  KeyRound,
  SquareTerminal,
  type LucideIcon,
} from '@lucide/svelte'
import {
  KeyringId,
  SecretKind,
  VaultId,
  type Keyring,
  type Secret,
  type Vault,
} from './model'

export const keyringById: Readonly<Record<KeyringId, Keyring>> = {
  [KeyringId.Personal]: {
    id: KeyringId.Personal,
    name: 'Personal',
    words: 'amber-harbor-lumen',
    first: VaultId.Citadel,
  },
  [KeyringId.Family]: {
    id: KeyringId.Family,
    name: 'Family',
    words: 'cedar-quill-orbit',
    first: VaultId.Home,
  },
}

export const keyrings: readonly Keyring[] = Object.values(keyringById)

export const vaultById: Readonly<Record<VaultId, Vault>> = {
  [VaultId.Citadel]: {
    id: VaultId.Citadel,
    keyringId: KeyringId.Personal,
    name: 'citadel',
  },
  [VaultId.Work]: {
    id: VaultId.Work,
    keyringId: KeyringId.Personal,
    name: 'work',
  },
  [VaultId.Home]: {
    id: VaultId.Home,
    keyringId: KeyringId.Family,
    name: 'home',
  },
}

export const vaults: readonly Vault[] = Object.values(vaultById)

/** The secret a shell shows until another one is opened. */
export const firstSecret: Secret = {
  id: 'github',
  vaultId: VaultId.Citadel,
  kind: SecretKind.Login,
  name: 'GitHub',
  detail: 'nora@fastmail.com',
}

export const seedSecrets: readonly Secret[] = [
  firstSecret,
  {
    id: 'fastmail',
    vaultId: VaultId.Citadel,
    kind: SecretKind.Login,
    name: 'Fastmail',
    detail: 'nora@fastmail.com',
  },
  {
    id: 'homelab-ssh',
    vaultId: VaultId.Citadel,
    kind: SecretKind.SshKey,
    name: 'homelab',
    detail: 'ed25519 · SHA256:4fQ2…k9Zw',
  },
  {
    id: 'bank-pin',
    vaultId: VaultId.Citadel,
    kind: SecretKind.Note,
    name: 'Bank card PINs',
    detail: 'Note · 3 lines',
  },
  {
    id: 'router',
    vaultId: VaultId.Citadel,
    kind: SecretKind.Login,
    name: 'Home router',
    detail: 'admin',
  },
  {
    id: 'aws-prod',
    vaultId: VaultId.Work,
    kind: SecretKind.ApiKey,
    name: 'AWS prod deploy',
    detail: 'AKIA…7QXM',
  },
  {
    id: 'deploy-ssh',
    vaultId: VaultId.Work,
    kind: SecretKind.SshKey,
    name: 'deploy@ci',
    detail: 'ed25519 · SHA256:pL0c…2mEa',
  },
  {
    id: 'linear',
    vaultId: VaultId.Work,
    kind: SecretKind.Login,
    name: 'Linear',
    detail: 'nora@studio.dev',
  },
  {
    id: 'wifi',
    vaultId: VaultId.Home,
    kind: SecretKind.Note,
    name: 'Wi-Fi password',
    detail: 'Note · 1 line',
  },
  {
    id: 'netflix',
    vaultId: VaultId.Home,
    kind: SecretKind.Login,
    name: 'Netflix',
    detail: 'family@fastmail.com',
  },
]

export type KindInfo = {
  readonly kind: SecretKind
  readonly label: string
  readonly icon: LucideIcon
  /** What a person copies most often from this kind of secret. */
  readonly copy: string
}

const kindByKind: Readonly<Record<SecretKind, KindInfo>> = {
  [SecretKind.Login]: {
    kind: SecretKind.Login,
    label: 'Login',
    icon: Globe,
    copy: 'Copy password',
  },
  [SecretKind.SshKey]: {
    kind: SecretKind.SshKey,
    label: 'SSH key',
    icon: SquareTerminal,
    copy: 'Copy public key',
  },
  [SecretKind.ApiKey]: {
    kind: SecretKind.ApiKey,
    label: 'API key',
    icon: KeyRound,
    copy: 'Copy key',
  },
  [SecretKind.Note]: {
    kind: SecretKind.Note,
    label: 'Note',
    icon: FileText,
    copy: 'Copy note',
  },
}

export const kinds: readonly KindInfo[] = Object.values(kindByKind)

export function kindInfo(kind: SecretKind): KindInfo {
  return kindByKind[kind]
}

export const recoveryWords: readonly string[] = [
  'orbit',
  'lantern',
  'quarry',
  'velvet',
  'sable',
  'harbor',
  'tundra',
  'ember',
  'cobalt',
  'mosaic',
  'willow',
  'zenith',
]
