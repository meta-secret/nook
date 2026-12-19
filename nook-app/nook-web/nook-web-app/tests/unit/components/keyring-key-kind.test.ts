import {
  assess_keyring_health,
  KeyringKeyKind,
  NookBrowserExtensionInstallation,
  NookBrowserExtensionMembership,
  NookKeyringLocalAccessKind,
  NookKeyringSetupState,
} from '$app-wasm'
import { render } from '@testing-library/svelte'
import type { ComponentProps } from 'svelte'
import { describe, expect, test, vi } from 'vitest'
import { ok } from 'neverthrow'
import KeyringCard from '$lib/components/keyrings/KeyringCard.svelte'
import KeyringPanel from '../../../../nook-web-shared/src/vault-app/lib/components/keyring-control/KeyringPanel.svelte'
import {
  KeyringCardStatus,
  type KeyringCardView,
} from '$lib/components/keyrings/keyring-card-model'
import {
  KeyringDirectoryLoadKind,
  KeyringDirectorySelectionKind,
} from '$lib/components/devices-access/keyring-directory-view'
import { KeyringActionOutcome } from '$lib/vault/keyring-control.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { en, ru } from '../../fixtures/locales'

type Locale = typeof en

type KindCase = {
  readonly kind: KeyringKeyKind
  readonly icon: string
  readonly label: (locale: Locale) => string
  readonly heading: (locale: Locale) => string
}

const kinds: readonly KindCase[] = [
  {
    kind: KeyringKeyKind.Passkey,
    icon: 'lucide-fingerprint',
    label: (locale) => locale.workspace.key_kind_passkey,
    heading: (locale) => locale.identity_overview.keys_link,
  },
  {
    kind: KeyringKeyKind.DevicePassphrase,
    icon: 'lucide-text-cursor-input',
    label: (locale) => locale.device_protection.device_passphrase_title,
    heading: (locale) => locale.device_protection.device_passphrase_title,
  },
  {
    kind: KeyringKeyKind.NotOnThisBrowser,
    icon: 'lucide-key-round',
    label: (locale) => locale.workspace.key_kind_none,
    heading: (locale) => locale.workspace.section_keys,
  },
]

const locales = [en, ru] as const

function card(kind: KeyringKeyKind): KeyringCardView {
  return {
    keyringId: 'keyring-personal',
    label: 'Personal',
    monogram: 'P',
    fingerprint: [],
    setupState: NookKeyringSetupState.Established,
    keyCount: 1,
    keyKind: kind,
    status: KeyringCardStatus.Locked,
    current: true,
    vaults: [],
  }
}

describe('keyring key kind from Rust', () => {
  test.each(
    kinds.flatMap((entry) => locales.map((locale) => ({ ...entry, locale }))),
  )(
    'the card badge and key summary name the stored key ($kind)',
    ({ kind, icon, label, locale }) => {
      const vault = VaultStateTestFixture.create()
      vault.translations = JSON.stringify(locale)
      const props: ComponentProps<typeof KeyringCard> = {
        vault,
        card: card(kind),
        onOpenVault: () => {},
      }
      const view = render(KeyringCard, props)

      const badge = view.getByTestId('keyring-card-key-kind')
      expect(badge.dataset.keyKind).toBe(String(kind))
      expect(badge.querySelector('svg')?.classList.contains(icon)).toBe(true)
      const summary = view.getByTestId('keyring-card-keys').textContent
      expect(summary).toContain(label(locale))
      if (kind !== KeyringKeyKind.Passkey)
        expect(summary).not.toContain(locale.workspace.key_kind_passkey)
    },
  )

  test.each(
    kinds.flatMap((entry) => locales.map((locale) => ({ ...entry, locale }))),
  )(
    'the overview details name the key this browser holds ($kind)',
    ({ kind, heading, locale }) => {
      const vault = VaultStateTestFixture.create()
      vault.translations = JSON.stringify(locale)
      vault.keyringDirectory = {
        kind: KeyringDirectoryLoadKind.Ready,
        view: {
          selection: {
            kind: KeyringDirectorySelectionKind.Selected,
            keyringId: 'keyring-personal',
          },
          keyrings: [
            {
              keyringId: 'keyring-personal',
              words: [],
              label: 'Personal',
              setupState: NookKeyringSetupState.Established,
              pendingJoin: false,
              keyKind: kind,
              localAccess: NookKeyringLocalAccessKind.CurrentBrowser,
              members: [],
              vaults: [],
            },
          ],
        },
      }
      vi.spyOn(vault.keyringControl, 'followOpenVault').mockResolvedValue(
        ok(KeyringActionOutcome.Completed),
      )
      const props = {
        vault,
        health: assess_keyring_health(
          0,
          0,
          1,
          3,
          NookBrowserExtensionInstallation.NotOffered,
          NookBrowserExtensionMembership.NotJoined,
        ),
        onOpen: () => {},
        onAddSyncProvider: () => {},
      } satisfies ComponentProps<typeof KeyringPanel>
      const view = render(KeyringPanel, props)

      const row = view.getByTestId('overview-keys').textContent
      expect(row).toContain(heading(locale))
      if (kind !== KeyringKeyKind.Passkey)
        expect(row).not.toContain(locale.identity_overview.keys_link)
    },
  )
})
