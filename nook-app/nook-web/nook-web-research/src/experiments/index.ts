import type { Component } from 'svelte'
import AccessChoreography from './vault/access-choreography/Experiment.svelte'
import CipherLedger from './vault/cipher-ledger/Experiment.svelte'
import CredentialAirlock from './vault/credential-airlock/Experiment.svelte'
import DistributedVaultPairing from './vault/distributed-vault-pairing/Experiment.svelte'
import EvidenceRoom from './vault/evidence-room/Experiment.svelte'
import SentinelCardStack from './vault/sentinel-card-stack/Experiment.svelte'
import SealedCapsule from './vault/sealed-capsule/Experiment.svelte'
import VaultTerminal from './vault/vault-terminal/Experiment.svelte'
import KeyLater from './nook-auth/key-later/Experiment.svelte'
import LandingHandoff from './nook-auth/landing-handoff/Experiment.svelte'
import WhatsThere from './nook-auth/whats-there/Experiment.svelte'
import KeyLaterSentinelCardStack from './vault-auth-workflow/key-later-sentinel-card-stack/Experiment.svelte'
import LandingSentinelCardStack from './vault-auth-workflow/landing-sentinel-card-stack/Experiment.svelte'
import AccessTerminal from './keys-management/access-terminal/Experiment.svelte'
import ChainStrength from './keys-management/chain-strength/Experiment.svelte'
import KeyIndex from './keys-management/key-index/Experiment.svelte'
import KeyringBridge from './keyring-management/keyring-bridge/Experiment.svelte'
import KeyringKeys from './keyring-management/keyring-keys/Experiment.svelte'
import KeyringSetup from './keyring-onboarding/setup/Experiment.svelte'
import FrozenAccessTerminal from './inspiration/access-terminal/Experiment.svelte'
import FrozenKeyringBridge from './inspiration/keyring-bridge/Experiment.svelte'
import FrozenKeyringAndKeys from './inspiration/keyring-and-keys/Experiment.svelte'
import HandoffStory from './inspiration/handoff-story/Experiment.svelte'
import MobileShellFourTabs from './mobile-shell/four-tabs/Experiment.svelte'
import MobileShellThreeTabs from './mobile-shell/three-tabs/Experiment.svelte'
import MobileShellVaultPicker from './mobile-shell/vault-picker/Experiment.svelte'

export interface ExperimentProps {
  navigate: (path: string) => void
}

export interface Experiment {
  slug: string
  category: ExperimentCategory
  subcategory: ExperimentSubcategory
  title: string
  description: string
  component: Component<ExperimentProps>
}

export interface ExperimentCategory {
  slug: string
  title: string
  description: string
}

enum ExperimentVersion {
  V1 = 'v1',
  V2 = 'v2',
  V3 = 'v3',
  V4 = 'v4',
}

export interface ExperimentSubcategory {
  categorySlug: string
  slug: ExperimentVersion
  title: string
  description: string
}

const auth: ExperimentCategory = {
  slug: 'nook-auth',
  title: 'Nook Auth',
  description:
    'Presence-first Open Nook entry concepts. Empty vs unlock, Simple vs Sentinel, deferred passkey.',
}
const workflow: ExperimentCategory = {
  slug: 'vault-auth-workflow',
  title: 'Vault Auth Workflow',
  description:
    'End-to-end auth → Sentinel setup. Key later and Landing both use: name vault → Simple or Sentinel → card stack (default) or vault terminal.',
}
const vault: ExperimentCategory = {
  slug: 'vault',
  title: 'Sentinel Vault',
  description:
    'Standalone threshold vault genesis directions — policy, participant keys, and seal.',
}
const keys: ExperimentCategory = {
  slug: 'keys-management',
  title: 'Keys Management',
  description:
    'Which of my passkeys opens this vault, and can I use it from this browser? Every sketch draws the same graph of passkeys, device keys, and vaults, shows the identifiers you would compare against a password manager, and supports three passkeys / one passkey / new browser.',
}
const keyringManagement: ExperimentCategory = {
  slug: 'identity-management',
  title: 'Identity Management',
  description: 'Small studies of identities and the public keys they keep.',
}
const keyringOnboarding: ExperimentCategory = {
  slug: 'identity-onboarding',
  title: 'Identity Onboarding',
  description:
    'Key management before vaults: create an identity on this browser or import one from a sync provider, then manage the keys that open it.',
}
const mobileShell: ExperimentCategory = {
  slug: 'mobile-shell',
  title: 'Mobile Shell',
  description:
    "How the phone app is organised around secrets: tabs, a vault picker, sync and protection, keys, settings, and deleting this browser's data. All three share one keyring, two vaults, and the same pages.",
}
const inspiration: ExperimentCategory = {
  slug: 'inspiration',
  title: 'Inspiration',
  description:
    'Sketches kept unchanged for their interaction or visual idea, not as candidates. They may read older fixtures.',
}

export const categories: ExperimentCategory[] = [
  auth,
  workflow,
  vault,
  keys,
  keyringManagement,
  keyringOnboarding,
  mobileShell,
  inspiration,
]

const authV1: ExperimentSubcategory = {
  categorySlug: 'nook-auth',
  slug: ExperimentVersion.V1,
  title: 'V1 · Shortlist',
  description:
    'Three kept directions. Toggle Empty / Vault exists in each sketch.',
}
const workflowV1: ExperimentSubcategory = {
  categorySlug: 'vault-auth-workflow',
  slug: ExperimentVersion.V1,
  title: 'V1 · Auth → Sentinel',
  description:
    'Click Build Sentinel vault to enter the adopted full UI. Card stack is the default destination; terminal is the alternate.',
}
const v1: ExperimentSubcategory = {
  categorySlug: 'vault',
  slug: ExperimentVersion.V1,
  title: 'V1 · Selected directions',
  description: 'The strongest visual directions for Sentinel genesis.',
}
const v2: ExperimentSubcategory = {
  categorySlug: 'vault',
  slug: ExperimentVersion.V2,
  title: 'V2 · Selected directions',
  description: 'The precision of Credential Airlock.',
}
const v3: ExperimentSubcategory = {
  categorySlug: 'vault',
  slug: ExperimentVersion.V3,
  title: 'V3 · Selected directions',
  description:
    'Evidence Room, Access Choreography, and the wallet-inspired card stack.',
}
const v4: ExperimentSubcategory = {
  categorySlug: 'vault',
  slug: ExperimentVersion.V4,
  title: 'V4 · Reference studies',
  description:
    "External interaction and visual references translated into Nook's Sentinel genesis model.",
}
const keysV1: ExperimentSubcategory = {
  categorySlug: 'keys-management',
  slug: ExperimentVersion.V1,
  title: 'V1 · Show possession',
  description:
    'Containment and inventory: what holds what, and what you own in total.',
}
const keysV3: ExperimentSubcategory = {
  categorySlug: 'keys-management',
  slug: ExperimentVersion.V3,
  title: 'V3 · Inspect the evidence',
  description:
    'Operator density: consoles and artifacts that put identifiers side by side.',
}
const keyringManagementV1: ExperimentSubcategory = {
  categorySlug: 'identity-management',
  slug: ExperimentVersion.V1,
  title: 'V1 · Identity and keys',
  description: 'One identity, shown as a simple group of keys.',
}
const keyringManagementV2: ExperimentSubcategory = {
  categorySlug: 'identity-management',
  slug: ExperimentVersion.V2,
  title: 'V2 · Identity and vault access',
  description:
    'Three perspectives on the many-to-many authorization relationship: identity-first, overview, and vault-first.',
}
const keyringOnboardingV1: ExperimentSubcategory = {
  categorySlug: 'identity-onboarding',
  slug: ExperimentVersion.V1,
  title: 'V1 · Setup',
  description:
    'Create an identity: passkey, Google Drive, then the identities Nook finds there — continue as a member, ask to join, or create one.',
}
const mobileShellV1: ExperimentSubcategory = {
  categorySlug: 'mobile-shell',
  slug: ExperimentVersion.V1,
  title: 'V1 · Three shells at 390 px',
  description:
    'Click through home → Sync → Add secret → More → keyring switcher → Delete data in each. Best viewed at phone width.',
}
const inspirationV1: ExperimentSubcategory = {
  categorySlug: 'inspiration',
  slug: ExperimentVersion.V1,
  title: 'V1 · Kept as-is',
  description:
    'Frozen references. Do not iterate on these; borrow from them instead.',
}

export const subcategories: ExperimentSubcategory[] = [
  authV1,
  workflowV1,
  v1,
  v2,
  v3,
  v4,
  keysV1,
  keysV3,
  keyringManagementV1,
  keyringManagementV2,
  keyringOnboardingV1,
  mobileShellV1,
  inspirationV1,
]

export const experiments: Experiment[] = [
  {
    slug: 'whats-there',
    category: auth,
    subcategory: authV1,
    title: "What's there?",
    description:
      'Literal presence inventory: empty chooser vs unlock an existing sealed vault.',
    component: WhatsThere,
  },
  {
    slug: 'landing-handoff',
    category: auth,
    subcategory: authV1,
    title: 'Landing handoff',
    description:
      'Continues the nokey.sh voice into Open Nook without a passkey wall.',
    component: LandingHandoff,
  },
  {
    slug: 'key-later',
    category: auth,
    subcategory: authV1,
    title: 'Key later',
    description:
      'Step timeline that keeps passkey as the last understanding, not the lobby.',
    component: KeyLater,
  },
  {
    slug: 'key-later-sentinel-card-stack',
    category: workflow,
    subcategory: workflowV1,
    title: 'Key later → Sentinel workflow · preferred',
    description:
      'Key later auth. Name vault → choose Simple or Sentinel → Simple create, or Sentinel interface (card stack / terminal).',
    component: KeyLaterSentinelCardStack,
  },
  {
    slug: 'landing-sentinel-card-stack',
    category: workflow,
    subcategory: workflowV1,
    title: 'Landing → Sentinel workflow',
    description:
      'Landing handoff auth. Same steps as Key later: name vault → Simple or Sentinel → card stack / terminal.',
    component: LandingSentinelCardStack,
  },
  {
    slug: 'cipher-ledger',
    category: vault,
    subcategory: v1,
    title: 'Cipher ledger',
    description:
      'An editorial genesis folio for naming the draft, inscribing N/K, and registering participant keys.',
    component: CipherLedger,
  },
  {
    slug: 'vault-terminal',
    category: vault,
    subcategory: v1,
    title: 'Vault terminal',
    description:
      'A keyboard-driven owner console for Sentinel policy, public-key import, and atomic genesis.',
    component: VaultTerminal,
  },
  {
    slug: 'sealed-capsule',
    category: vault,
    subcategory: v1,
    title: 'Sealed capsule · landing favorite',
    description:
      'The preferred landing-page direction: one quiet, protected data capsule.',
    component: SealedCapsule,
  },
  {
    slug: 'credential-airlock',
    category: vault,
    subcategory: v2,
    title: 'Credential airlock',
    description:
      'Four explicit chambers for name, N/K policy, manual key intake, and atomic genesis.',
    component: CredentialAirlock,
  },
  {
    slug: 'evidence-room',
    category: vault,
    subcategory: v3,
    title: 'Evidence room',
    description:
      'A forensic case file where every Sentinel genesis prerequisite becomes a sealed exhibit.',
    component: EvidenceRoom,
  },
  {
    slug: 'access-choreography',
    category: vault,
    subcategory: v3,
    title: 'Access choreography',
    description:
      'Sentinel genesis staged as four precise movements performed by the vault owner.',
    component: AccessChoreography,
  },
  {
    slug: 'sentinel-card-stack',
    category: vault,
    subcategory: v3,
    title: 'Sentinel card stack',
    description:
      'A dark wallet-inspired control surface where participant keys become a selectable cryptographic card stack.',
    component: SentinelCardStack,
  },
  {
    slug: 'distributed-vault-pairing',
    category: vault,
    subcategory: v4,
    title: 'Distributed vault pairing',
    description:
      'A restrained dark operations console for K-of-N policy and participant public-key onboarding.',
    component: DistributedVaultPairing,
  },
  {
    slug: 'key-index',
    category: keys,
    subcategory: keysV1,
    title: 'Key index',
    description:
      'Your device stands at the head of a permanent index; selecting anything answers in plain identifier chips.',
    component: KeyIndex,
  },
  {
    slug: 'chain-strength',
    category: keys,
    subcategory: keysV3,
    title: 'Chain strength',
    description:
      'Identities are rounded tags, vaults are boxes. Each vault leads its row and its ways in fan out to the right.',
    component: ChainStrength,
  },
  {
    slug: 'access-terminal',
    category: keys,
    subcategory: keysV3,
    title: 'Access terminal',
    description:
      'Keyboard-first console. Query an identifier, or print the whole thing as vault-centric ASCII.',
    component: AccessTerminal,
  },
  {
    slug: 'identity-setup',
    category: keyringOnboarding,
    subcategory: keyringOnboardingV1,
    title: 'Identity setup',
    description:
      'Create or use a passkey, connect Google Drive, read its Nook folder, and finish as a member, by a join request, or with a new named identity.',
    component: KeyringSetup,
  },
  {
    slug: 'identity-keys',
    category: keyringManagement,
    subcategory: keyringManagementV1,
    title: 'Identity and keys',
    description:
      'One identity in the center, connected to the three keys it keeps.',
    component: KeyringKeys,
  },
  {
    slug: 'identity-bridge',
    category: keyringManagement,
    subcategory: keyringManagementV2,
    title: 'Identity bridge',
    description:
      'Identity-first: device evidence flows into one identity, then authorization grants flow out to vaults.',
    component: KeyringBridge,
  },
  {
    slug: 'mobile-shell-four-tabs',
    category: mobileShell,
    subcategory: mobileShellV1,
    title: 'A · Four tabs',
    description:
      'Secrets · Sync · Keys · More tabs under a keyring-switcher header. The local-only banner opens the sync journey.',
    component: MobileShellFourTabs,
  },
  {
    slug: 'mobile-shell-three-tabs',
    category: mobileShell,
    subcategory: mobileShellV1,
    title: 'B · Three tabs',
    description:
      'Secrets · Sync · Keys tabs; More becomes a full page behind the header menu.',
    component: MobileShellThreeTabs,
  },
  {
    slug: 'mobile-shell-vault-picker',
    category: mobileShell,
    subcategory: mobileShellV1,
    title: 'C · Vault picker',
    description:
      'No tab bar. Home picks a vault, a vault opens full-screen with its dock, and Sync, Keys and More sit in the header.',
    component: MobileShellVaultPicker,
  },
  {
    slug: 'frozen-identity-bridge',
    category: inspiration,
    subcategory: inspirationV1,
    title: 'Identity bridge · kept',
    description: 'Frozen horizontal device → identity → vault bridge.',
    component: FrozenKeyringBridge,
  },
  {
    slug: 'frozen-identity-and-keys',
    category: inspiration,
    subcategory: inspirationV1,
    title: 'Identity and keys · kept',
    description:
      'Frozen copy of the identity → device → installation key hierarchy.',
    component: FrozenKeyringAndKeys,
  },
  {
    slug: 'frozen-access-terminal',
    category: inspiration,
    subcategory: inspirationV1,
    title: 'Access terminal · kept',
    description:
      'Query the graph by identifier and print it as ASCII. Frozen before iteration.',
    component: FrozenAccessTerminal,
  },
  {
    slug: 'handoff-story',
    category: inspiration,
    subcategory: inspirationV1,
    title: 'Handoff story',
    description:
      'Kept for its act rail: a fixed index that keeps the whole set visible while you read one part.',
    component: HandoffStory,
  },
]
