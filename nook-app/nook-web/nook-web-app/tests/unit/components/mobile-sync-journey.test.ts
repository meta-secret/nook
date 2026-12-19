import { describe, expect, test } from 'vitest'
import {
  assess_keyring_health,
  NookBrowserExtensionInstallation,
  NookBrowserExtensionMembership,
} from '$app-wasm'
import {
  mobileSyncCopy,
  mobileSyncJourney,
  type MobileSyncJourneyRequest,
} from '$lib/components/mobile-shell/mobile-sync-journey'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'

describe('phone sync journey', () => {
  test.each([
    [0, 1, 'here', I18N_KEYS.WorkspaceMobileSyncLocalTitle],
    [1, 1, 'cloud', I18N_KEYS.WorkspaceMobileSyncKeptTitle],
    [1, 2, 'devices', I18N_KEYS.WorkspaceMobileSyncSharedTitle],
  ] as const)(
    'projects %i providers and %i devices from keyring health',
    (copies, devices, current, title) => {
      const vault = VaultStateTestFixture.create()
      const { stage } = assess_keyring_health(
        copies,
        copies,
        devices,
        3,
        NookBrowserExtensionInstallation.NotOffered,
        NookBrowserExtensionMembership.NotJoined,
      )
      const request: MobileSyncJourneyRequest = {
        vault,
        stage,
        keyringName: 'Personal',
      }
      const diagram = mobileSyncJourney(request)
      expect(diagram.label).toContain(request.keyringName)
      expect(
        diagram.nodes.filter((node) => node.current).map((node) => node.testId),
      ).toEqual(['mobile-sync-journey-' + current])
      expect(mobileSyncCopy(stage).title).toBe(title)
    },
  )
})
