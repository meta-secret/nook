import { describe, expect, test, vi } from 'vitest'
import {
  DeviceAccessKeyringState,
  DeviceAccessProtectionKind,
  NookKeyringLocalAccessKind,
  NookKeyringSetupState,
  PasskeyKeeperKind,
  KeyringKeyKind,
} from '$app-wasm'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import {
  type DashboardText,
  type DashboardTimestamp,
  type DashboardView,
  KnownDashboardText,
  UnknownDashboardText,
  DashboardTimestampKind,
} from '../../../../nook-web-shared/src/vault-app/lib/components/devices-access-dashboard-state'
import { AccessChainStage } from '../../../../nook-web-shared/src/vault-app/lib/components/devices-access/access-chain'
import {
  KeyringAccessPresentation,
  KeyringAccessKeyKind,
} from '../../../../nook-web-shared/src/vault-app/lib/components/devices-access/keyring-access-list'
import type { KeyringDirectoryEntry } from '../../../../nook-web-shared/src/vault-app/lib/components/devices-access/keyring-directory-view'
import {
  KeyringKeyInventory,
  KeyringKeyInventoryRowKind,
} from '../../../../nook-web-shared/src/vault-app/lib/components/devices-access/keyring-key-inventory'
import { PasskeyCardSummaryKind } from '../../../../nook-web-shared/src/vault-app/lib/components/devices-access/passkey-card'
import { CurrentDeviceName } from '$lib/components/settings/current-device-name'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

const known = (value: string): DashboardText => new KnownDashboardText(value)

const unknownText: DashboardText = new UnknownDashboardText()

const knownTime: DashboardTimestamp = {
  kind: DashboardTimestampKind.Known,
  value: '2026-03-01T12:00:00.000',
}

type TranslationRequest =
  | string
  | {
      readonly key: string
      readonly replacements: Readonly<Record<string, string>>
    }

const vault = VaultStateTestFixture.create()
vi.spyOn(vault, 't').mockImplementation((request: TranslationRequest) =>
  typeof request === 'string'
    ? request
    : `${request.key}(${JSON.stringify(request.replacements)})`,
)

function passkeyView(): DashboardView {
  return {
    protection: DeviceAccessProtectionKind.PasskeyStandard,
    keyringState: DeviceAccessKeyringState.Unlocked,
    deviceId: known('device_5678'),
    credentialId: known('passkey_1234'),
    passkeyName: known('Work laptop'),
    providerLabel: known('Proton Pass'),
    createdAt: knownTime,
    lastUsedAt: knownTime,
    keeper: PasskeyKeeperKind.ProtonPass,
    vaults: [],
  }
}

describe('keyring access cards', () => {
  test('names a passkey by its editable Nook name', () => {
    // The date-time separator depends on the ICU version.
    const recordedAt: unknown = expect.stringMatching(/^Mar 1, 2026.*12:00 PM$/)
    const buildKeyringAccessCardsArgs: ConstructorParameters<
      typeof KeyringAccessPresentation
    >[0] = {
      vault,
      view: passkeyView(),
    }
    const cards = new KeyringAccessPresentation(buildKeyringAccessCardsArgs)
      .cards
    expect(cards).toHaveLength(1)
    expect(cards[0]).toMatchObject({
      kind: KeyringAccessKeyKind.Passkey,
      stage: AccessChainStage.Unlock,
      title: 'Work laptop',
      typeLabel: I18N_KEYS.DevicesAccessKeyTypePasskey,
      passkeySummary: {
        kind: PasskeyCardSummaryKind.Present,
        summary: {
          title: 'Work laptop',
          facts: [
            {
              kind: 'fingerprint',
              label: I18N_KEYS.DevicesAccessCredentialId,
              value: 'passkey_1234',
            },
            {
              kind: 'keeper',
              label: I18N_KEYS.DevicesAccessKeeperLabel,
              value: 'Proton Pass',
            },
            {
              kind: 'created',
              label: I18N_KEYS.DevicesAccessCreated,
              value: recordedAt,
            },
            {
              kind: 'last-used',
              label: I18N_KEYS.DevicesAccessLastUsedColumn,
              value: recordedAt,
            },
          ],
        },
      },
    })
  })

  test('keeps the app as subordinate context when a passkey protects it', () => {
    const buildKeyringAccessCardsArgs: ConstructorParameters<
      typeof KeyringAccessPresentation
    >[0] = {
      vault,
      view: passkeyView(),
    }
    const cards = new KeyringAccessPresentation(buildKeyringAccessCardsArgs)
      .cards
    expect(cards.map((card) => card.kind)).toEqual([
      KeyringAccessKeyKind.Passkey,
    ])
  })

  test('keeps an unnamed passkey title when the keeper is unknown', () => {
    const buildKeyringAccessCardsArgs: ConstructorParameters<
      typeof KeyringAccessPresentation
    >[0] = {
      vault,
      view: {
        ...passkeyView(),
        passkeyName: unknownText,
      },
    }
    const cards = new KeyringAccessPresentation(buildKeyringAccessCardsArgs)
      .cards
    expect(cards[0]?.title).toBe(I18N_KEYS.DevicesAccessPasskeyUnnamed)
  })
})

describe('keyring key inventory', () => {
  test('nests the protected app and keeps remote apps in a linked group', () => {
    const view = passkeyView()
    const keyring: KeyringDirectoryEntry = {
      keyringId: 'keyring_personal',
      words: [],
      label: 'Personal',
      setupState: NookKeyringSetupState.Established,
      pendingJoin: false,
      keyKind: KeyringKeyKind.Passkey,
      localAccess: NookKeyringLocalAccessKind.CurrentBrowser,
      members: [
        {
          appId: 'device_5678',
          label: known('Nook on MacBook'),
          currentBrowser: true,
          localProtection: DeviceAccessProtectionKind.PasskeyStandard,
        },
        {
          appId: 'device_peer',
          label: known('Nook on phone'),
          currentBrowser: false,
          localProtection: DeviceAccessProtectionKind.Missing,
        },
      ],
      vaults: [],
    }
    const buildKeyringKeyInventoryArgs: ConstructorParameters<
      typeof KeyringKeyInventory
    >[0] = { vault, keyring, view }

    const rows = new KeyringKeyInventory(buildKeyringKeyInventoryArgs).rows

    expect(rows.map((row) => row.kind)).toEqual([
      KeyringKeyInventoryRowKind.Protector,
      KeyringKeyInventoryRowKind.Apps,
    ])
    const protector = rows[0]
    if (!protector) expect.fail('protector row is required')
    expect(protector.title).toBe('Work laptop')
    expect(protector.kind).toBe(KeyringKeyInventoryRowKind.Protector)
    expect(protector.passkeySummary.kind).toBe(PasskeyCardSummaryKind.Present)
    if (protector.passkeySummary.kind === PasskeyCardSummaryKind.Present) {
      expect(protector.passkeySummary.summary.title).toBe('Work laptop')
      expect(
        protector.passkeySummary.summary.facts.map((fact) => fact.value),
      ).toEqual(expect.arrayContaining(['passkey_1234', 'Proton Pass']))
    }
    expect(protector.apps).toEqual([
      expect.objectContaining({
        title: 'Nook on MacBook',
        appId: 'device_5678',
      }),
    ])
    expect(rows[1]).toMatchObject({
      apps: [
        {
          title: 'Nook on phone',
          appId: 'device_peer',
        },
      ],
    })
  })

  test('does not borrow current-browser evidence for another keyring', () => {
    const view = passkeyView()
    const keyring: KeyringDirectoryEntry = {
      keyringId: 'keyring_work',
      words: [],
      label: 'Work',
      setupState: NookKeyringSetupState.Established,
      pendingJoin: false,
      keyKind: KeyringKeyKind.NotOnThisBrowser,
      localAccess: NookKeyringLocalAccessKind.OtherInstallation,
      members: [
        {
          appId: 'device_peer',
          label: known('Nook on work phone'),
          currentBrowser: false,
          localProtection: DeviceAccessProtectionKind.Missing,
        },
      ],
      vaults: [],
    }
    const buildKeyringKeyInventoryArgs: ConstructorParameters<
      typeof KeyringKeyInventory
    >[0] = { vault, keyring, view }

    const rows = new KeyringKeyInventory(buildKeyringKeyInventoryArgs).rows

    expect(rows).toHaveLength(1)
    expect(rows[0]).toMatchObject({
      kind: KeyringKeyInventoryRowKind.Apps,
      apps: [
        {
          title: 'Nook on work phone',
          relationship: `${I18N_KEYS.DevicesAccessAppLinkedToIdentity}(${JSON.stringify({ identity: 'Work' })})`,
        },
      ],
    })
  })

  test('distinguishes unlabeled apps without exposing their identifiers', () => {
    const view = passkeyView()
    const keyring: KeyringDirectoryEntry = {
      keyringId: 'keyring_work',
      words: [],
      label: 'Work',
      setupState: NookKeyringSetupState.Established,
      pendingJoin: false,
      keyKind: KeyringKeyKind.NotOnThisBrowser,
      localAccess: NookKeyringLocalAccessKind.OtherInstallation,
      members: [
        {
          appId: 'app_peer_12345678',
          label: unknownText,
          currentBrowser: false,
          localProtection: DeviceAccessProtectionKind.Missing,
        },
        {
          appId: 'app_peer_87654321',
          label: unknownText,
          currentBrowser: false,
          localProtection: DeviceAccessProtectionKind.Missing,
        },
      ],
      vaults: [],
    }
    const buildKeyringKeyInventoryArgs: ConstructorParameters<
      typeof KeyringKeyInventory
    >[0] = { vault, keyring, view }

    const rows = new KeyringKeyInventory(buildKeyringKeyInventoryArgs).rows

    expect(rows[0]?.apps.map((app) => app.title)).toEqual([
      `${I18N_KEYS.DevicesAccessOtherAppKey}(${JSON.stringify({ count: '1' })})`,
      `${I18N_KEYS.DevicesAccessOtherAppKey}(${JSON.stringify({ count: '2' })})`,
    ])
    expect(rows[0]?.apps.map((app) => app.appId)).toEqual([
      'app_peer_12345678',
      'app_peer_87654321',
    ])
  })

  test('an unnamed app describes this browser locally only when it has a vault', () => {
    const keyring: KeyringDirectoryEntry = {
      keyringId: 'keyring_home',
      words: [],
      label: 'Home',
      setupState: NookKeyringSetupState.Established,
      pendingJoin: false,
      keyKind: KeyringKeyKind.Passkey,
      localAccess: NookKeyringLocalAccessKind.CurrentBrowser,
      members: [
        {
          appId: 'device_5678',
          label: unknownText,
          currentBrowser: true,
          localProtection: DeviceAccessProtectionKind.PasskeyStandard,
        },
      ],
      vaults: [],
    }
    const request: ConstructorParameters<typeof KeyringKeyInventory>[0] = {
      keyring,
      view: passkeyView(),
      vault,
    }
    const empty = new KeyringKeyInventory(request)
    expect(empty.rows[0]?.apps[0]?.title).toBe(
      I18N_KEYS.DevicesAccessThisBrowserAppKey,
    )

    const active: typeof request = {
      ...request,
      keyring: {
        ...keyring,
        vaults: [
          {
            storeId: 'store_personal',
            label: 'Personal',
            verified: true,
            verifiedAt: unknownText,
            lastLocalUpdateAt: unknownText,
          },
        ],
      },
    }
    const inventory = new KeyringKeyInventory(active)
    const nameRequest: ConstructorParameters<typeof CurrentDeviceName>[0] = {
      t: vault.t,
    }
    expect(inventory.rows[0]?.apps[0]?.title).toBe(
      new CurrentDeviceName(nameRequest).text,
    )
    expect(keyring.members[0]?.label).toBe(unknownText)
  })

  test('labels the live companion member as companion-owned', () => {
    const view = passkeyView()
    view.protection = DeviceAccessProtectionKind.CompanionSession
    const keyring: KeyringDirectoryEntry = {
      keyringId: 'keyring_work',
      words: [],
      label: 'Work',
      setupState: NookKeyringSetupState.Established,
      pendingJoin: false,
      keyKind: KeyringKeyKind.NotOnThisBrowser,
      localAccess: NookKeyringLocalAccessKind.CurrentBrowser,
      members: [
        {
          appId: 'app_companion_12345678',
          label: unknownText,
          currentBrowser: true,
          localProtection: DeviceAccessProtectionKind.CompanionSession,
        },
      ],
      vaults: [],
    }
    const buildKeyringKeyInventoryArgs: ConstructorParameters<
      typeof KeyringKeyInventory
    >[0] = { vault, keyring, view }

    const rows = new KeyringKeyInventory(buildKeyringKeyInventoryArgs).rows

    expect(rows[0]).toMatchObject({
      kind: KeyringKeyInventoryRowKind.Protector,
      apps: [
        {
          title: I18N_KEYS.DevicesAccessCompanionSession,
        },
      ],
    })
  })

  test('does not invent a protector for an unprepared browser', () => {
    const view = passkeyView()
    view.protection = DeviceAccessProtectionKind.Missing
    const keyring: KeyringDirectoryEntry = {
      keyringId: 'keyring_personal',
      words: [],
      label: 'Personal',
      setupState: NookKeyringSetupState.Established,
      pendingJoin: false,
      keyKind: KeyringKeyKind.NotOnThisBrowser,
      localAccess: NookKeyringLocalAccessKind.CurrentBrowser,
      members: [
        {
          appId: 'device_5678',
          label: known('Nook in this browser'),
          currentBrowser: true,
          localProtection: DeviceAccessProtectionKind.Missing,
        },
      ],
      vaults: [],
    }
    const buildKeyringKeyInventoryArgs: ConstructorParameters<
      typeof KeyringKeyInventory
    >[0] = { vault, keyring, view }

    const rows = new KeyringKeyInventory(buildKeyringKeyInventoryArgs).rows

    expect(rows).toHaveLength(1)
    expect(rows[0]?.kind).toBe(KeyringKeyInventoryRowKind.Apps)
  })
})
