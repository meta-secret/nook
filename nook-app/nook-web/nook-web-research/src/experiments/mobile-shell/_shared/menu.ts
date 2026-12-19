import {
  FileDown,
  FileSpreadsheet,
  FolderPlus,
  KeySquare,
  PencilLine,
  Shield,
  type LucideIcon,
} from '@lucide/svelte'

export type MenuItem = {
  readonly id: string
  readonly label: string
  readonly hint: string
  readonly icon: LucideIcon
}

export const importSources: readonly MenuItem[] = [
  {
    id: 'bitwarden',
    label: 'Bitwarden',
    hint: 'Unencrypted .json export',
    icon: Shield,
  },
  {
    id: 'onepassword',
    label: '1Password',
    hint: '.1pux export',
    icon: KeySquare,
  },
  {
    id: 'csv',
    label: 'CSV file',
    hint: 'Any password manager',
    icon: FileSpreadsheet,
  },
]

export const vaultActions: readonly MenuItem[] = [
  {
    id: 'new-vault',
    label: 'New vault',
    hint: 'Another place for secrets',
    icon: FolderPlus,
  },
  {
    id: 'rename-vault',
    label: 'Rename vault',
    hint: 'Only you see the name',
    icon: PencilLine,
  },
  {
    id: 'export-vault',
    label: 'Export vault',
    hint: 'Encrypted backup file',
    icon: FileDown,
  },
]
