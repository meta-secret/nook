import { describe, expect, test } from 'vitest'
import {
  DeviceAccessProtectionKind,
  NookKeyringLocalAccessKind,
  NookKeyringSetupState,
  KeyringKeyKind,
} from '$app-wasm'
import {
  KeyringCardProjection,
  KeyringCardStatus,
  KeyringVaultRowState,
  type KeyringCardSource,
} from '../../../../nook-web-shared/src/vault-app/lib/components/keyrings/keyring-card-model'
import type {
  KeyringDirectoryEntry,
  KeyringMemberView,
} from '../../../../nook-web-shared/src/vault-app/lib/components/devices-access/keyring-directory-view'
import {
  UnknownDashboardText,
  type DashboardText,
} from '../../../../nook-web-shared/src/vault-app/lib/components/devices-access-dashboard-state'

const unknown: DashboardText = new UnknownDashboardText()

function member(
  appId: string,
  protection: DeviceAccessProtectionKind,
): KeyringMemberView {
  return {
    appId,
    label: unknown,
    currentBrowser: false,
    localProtection: protection,
  }
}

function vaultAccess(storeId: string, label: string) {
  return {
    storeId,
    label,
    verified: true,
    verifiedAt: unknown,
    lastLocalUpdateAt: unknown,
  }
}

const personal: KeyringDirectoryEntry = {
  keyringId: 'id_3f2a9c0b71de4e58aa10',
  words: ['amber', 'falcon', 'tide'],
  label: 'Personal',
  setupState: NookKeyringSetupState.Established,
  pendingJoin: false,
  keyKind: KeyringKeyKind.Passkey,
  localAccess: NookKeyringLocalAccessKind.CurrentBrowser,
  members: [
    member('browser', DeviceAccessProtectionKind.PasskeyStandard),
    member('phone', DeviceAccessProtectionKind.PasskeyAntiHacker),
  ],
  vaults: [
    vaultAccess('store_a', 'Old label'),
    vaultAccess('store_gone', 'Gone'),
  ],
}

const work: KeyringDirectoryEntry = {
  keyringId: 'id_work',
  words: [],
  label: 'Work',
  setupState: NookKeyringSetupState.Established,
  pendingJoin: false,
  keyKind: KeyringKeyKind.Passkey,
  localAccess: NookKeyringLocalAccessKind.ThisBrowser,
  members: [member('laptop', DeviceAccessProtectionKind.PasskeyAntiHacker)],
  vaults: [vaultAccess('store_w', 'Acme')],
}

const elsewhere: KeyringDirectoryEntry = {
  keyringId: 'id_far',
  words: [],
  label: 'Family',
  setupState: NookKeyringSetupState.Established,
  pendingJoin: false,
  keyKind: KeyringKeyKind.NotOnThisBrowser,
  localAccess: NookKeyringLocalAccessKind.OtherInstallation,
  members: [],
  vaults: [],
}

function source(authenticated: boolean): KeyringCardSource {
  return {
    keyrings: [personal, work, elsewhere],
    localVaults: [
      { storeId: 'store_a', label: 'Personal vault' },
      { storeId: 'store_b', label: 'Family photos' },
    ],
    currentLogVaults: [],
    awayVaultNames: new Map(),
    openStoreId: authenticated ? 'store_a' : '',
    authenticated,
    keyringUnlocked: authenticated,
  }
}

describe('keyring card projection', () => {
  test('reports each keyring status for this browser session', () => {
    const cards = new KeyringCardProjection(source(true)).cards
    expect(cards.map((card) => card.status)).toEqual([
      KeyringCardStatus.Unlocked,
      KeyringCardStatus.Inactive,
      KeyringCardStatus.Elsewhere,
    ])
    const locked = new KeyringCardProjection(source(false)).cards
    expect(locked[0]?.status).toBe(KeyringCardStatus.Locked)
  })

  test('an unlocked keyring stays unlocked with no vault open', () => {
    const keyringOnly: KeyringCardSource = {
      ...source(false),
      keyringUnlocked: true,
    }
    const [current] = new KeyringCardProjection(keyringOnly).cards
    expect(current?.status).toBe(KeyringCardStatus.Unlocked)
    expect(
      current?.vaults.some((row) => row.state === KeyringVaultRowState.Open),
    ).toBe(false)
  })

  test('lists the current keyring vaults with local labels and the open vault', () => {
    const [current] = new KeyringCardProjection(source(true)).cards
    expect(current?.vaults).toEqual([
      {
        storeId: 'store_a',
        label: 'Personal vault',
        state: KeyringVaultRowState.Open,
      },
      {
        storeId: 'store_gone',
        label: 'Gone',
        state: KeyringVaultRowState.Unavailable,
      },
      {
        storeId: 'store_b',
        label: 'Family photos',
        state: KeyringVaultRowState.Available,
      },
    ])
  })

  test('lists vaults the current keyring log holds but this browser does not', () => {
    const withLog: KeyringCardSource = {
      ...source(true),
      currentLogVaults: ['store_a', 'store_away'],
      awayVaultNames: new Map(),
    }
    const [current, workCard] = new KeyringCardProjection(withLog).cards
    expect(current?.vaults).toContainEqual({
      storeId: 'store_away',
      label: 'store_away',
      state: KeyringVaultRowState.Unavailable,
    })
    expect(
      current?.vaults.filter((row) => row.storeId === 'store_a'),
    ).toHaveLength(1)
    expect(workCard?.vaults.some((row) => row.storeId === 'store_away')).toBe(
      false,
    )
  })

  test('a vault just opened from the sync provider is open, not away, before its first local save', () => {
    const justOpened: KeyringCardSource = {
      ...source(true),
      currentLogVaults: ['store_away'],
      awayVaultNames: new Map(),
      openStoreId: 'store_away',
    }
    const [current] = new KeyringCardProjection(justOpened).cards
    expect(current?.vaults).toContainEqual({
      storeId: 'store_away',
      label: 'store_away',
      state: KeyringVaultRowState.Open,
    })
  })

  test('a vault this browser does not hold shows the name read from its provider, or its id until then', () => {
    const withNames: KeyringCardSource = {
      ...source(true),
      currentLogVaults: ['store_a', 'store_away', 'store_unread'],
      awayVaultNames: new Map([
        ['store_away', { state: 'named', name: 'Travel' }],
      ]),
    }
    const [current] = new KeyringCardProjection(withNames).cards
    expect(current?.vaults).toContainEqual({
      storeId: 'store_away',
      label: 'Travel',
      state: KeyringVaultRowState.Unavailable,
    })
    expect(current?.vaults).toContainEqual({
      storeId: 'store_unread',
      label: 'store_unread',
      state: KeyringVaultRowState.Unavailable,
    })
  })

  test('never offers another keyring vault for opening here', () => {
    const cards = new KeyringCardProjection(source(true)).cards
    expect(cards[1]?.vaults).toEqual([
      {
        storeId: 'store_w',
        label: 'Acme',
        state: KeyringVaultRowState.Unavailable,
      },
    ])
  })

  test('summarises key kinds and counts', () => {
    const cards = new KeyringCardProjection(source(false)).cards
    expect(cards.map((card) => [card.keyKind, card.keyCount])).toEqual([
      [KeyringKeyKind.Passkey, 2],
      [KeyringKeyKind.Passkey, 1],
      [KeyringKeyKind.NotOnThisBrowser, 0],
    ])
  })

  test('derives a stable monogram and shows the keyring words', () => {
    const first = new KeyringCardProjection(source(false)).cards[0]
    const again = new KeyringCardProjection(source(true)).cards[0]
    expect(first?.monogram).toBe('P')
    expect(first?.fingerprint).toEqual(['amber', 'falcon', 'tide'])
    expect(again?.monogram).toBe(first?.monogram)
  })

  test('puts the keyring this browser uses first, keeping the rest in order', () => {
    const switched: KeyringCardSource = {
      ...source(false),
      keyrings: [work, elsewhere, personal],
    }
    const cards = new KeyringCardProjection(switched).cards
    expect(cards.map((card) => card.label)).toEqual([
      'Personal',
      'Work',
      'Family',
    ])
  })

  test('totals keyrings, keys, vaults, and unlocked keyrings', () => {
    expect(new KeyringCardProjection(source(true)).totals).toEqual({
      keyrings: 3,
      keys: 3,
      vaults: 4,
      unlocked: 1,
    })
  })
})

describe('KeyringCardProjection vault ownership', () => {
  test('lists every vault under exactly one keyring', () => {
    const sharedClaim: KeyringDirectoryEntry = {
      ...work,
      vaults: [vaultAccess('store_w', 'Acme'), vaultAccess('store_a', 'A')],
    }
    const ownershipSource: KeyringCardSource = {
      keyrings: [sharedClaim, personal],
      localVaults: [
        { storeId: 'store_a', label: 'Personal vault' },
        { storeId: 'store_w', label: 'Acme' },
        { storeId: 'store_new', label: 'Fresh' },
      ],
      currentLogVaults: [],
      awayVaultNames: new Map(),
      openStoreId: '',
      authenticated: false,
      keyringUnlocked: false,
    }
    const cards = new KeyringCardProjection(ownershipSource).cards
    const rowsOf = (keyringId: string) =>
      cards
        .filter((card) => card.keyringId === keyringId)
        .flatMap((card) => card.vaults.map((row) => row.storeId))

    expect(rowsOf(personal.keyringId)).toEqual([
      'store_a',
      'store_gone',
      'store_new',
    ])
    expect(rowsOf(work.keyringId)).toEqual(['store_w'])
    const all = cards.flatMap((card) => card.vaults.map((row) => row.storeId))
    expect(new Set(all).size).toBe(all.length)
  })

  test('puts a local vault no keyring claims on the first keyring stored here', () => {
    const noCurrent: KeyringCardSource = {
      keyrings: [work, elsewhere],
      localVaults: [
        { storeId: 'store_w', label: 'Acme' },
        { storeId: 'store_orphan', label: 'Orphan' },
      ],
      currentLogVaults: [],
      awayVaultNames: new Map(),
      openStoreId: '',
      authenticated: false,
      keyringUnlocked: false,
    }
    const projection = new KeyringCardProjection(noCurrent)

    expect(projection.unlistedVaults).toEqual([])
    // With no keyring in use here, its vaults stay openable: unlocking one
    // is how a lost keyring key is recovered.
    expect(projection.cards[0]?.vaults).toEqual([
      {
        storeId: 'store_w',
        label: 'Acme',
        state: KeyringVaultRowState.Available,
      },
      {
        storeId: 'store_orphan',
        label: 'Orphan',
        state: KeyringVaultRowState.Available,
      },
    ])
  })

  test('lists local vaults apart only when no keyring is stored here', () => {
    const onlyElsewhere: KeyringCardSource = {
      keyrings: [elsewhere],
      localVaults: [{ storeId: 'store_orphan', label: 'Orphan' }],
      currentLogVaults: [],
      awayVaultNames: new Map(),
      openStoreId: '',
      authenticated: false,
      keyringUnlocked: false,
    }

    const unlisted = new KeyringCardProjection(onlyElsewhere).unlistedVaults

    expect(unlisted.map((vault) => vault.storeId)).toEqual(['store_orphan'])
  })

  test('marks another keyring vault stored here as opening through that keyring', () => {
    const storedHere: KeyringCardSource = {
      ...source(true),
      localVaults: [
        ...source(true).localVaults,
        { storeId: 'store_w', label: 'Acme' },
      ],
    }

    const workCard = new KeyringCardProjection(storedHere).cards[1]

    expect(workCard?.vaults).toEqual([
      {
        storeId: 'store_w',
        label: 'Acme',
        state: KeyringVaultRowState.Dormant,
      },
    ])
  })

  test('lists no stray vaults when the current keyring holds them all', () => {
    expect(new KeyringCardProjection(source(false)).unlistedVaults).toEqual([])
  })

  test('a stored vault still opens after this browser lost its keyring key', () => {
    const lostKey: KeyringCardSource = {
      keyrings: [
        {
          ...personal,
          setupState: NookKeyringSetupState.Established,
          pendingJoin: false,
          localAccess: NookKeyringLocalAccessKind.OtherInstallation,
        },
      ],
      localVaults: [{ storeId: 'store_a', label: 'Personal vault' }],
      currentLogVaults: [],
      awayVaultNames: new Map(),
      openStoreId: '',
      authenticated: false,
      keyringUnlocked: false,
    }

    const rows = new KeyringCardProjection(lostKey).cards.flatMap(
      (card) => card.vaults,
    )

    expect(rows.find((row) => row.storeId === 'store_a')?.state).toBe(
      KeyringVaultRowState.Available,
    )
    expect(rows.find((row) => row.storeId === 'store_gone')?.state).toBe(
      KeyringVaultRowState.Unavailable,
    )
  })
})

describe('KeyringCardProjection current keyring vaults', () => {
  test('owns only the vaults on the current card, not another keyring stored here', () => {
    // The Manage → Vaults list: "Travel test" in use must not list
    // "Personal vault", which belongs to the "Personal" keyring.
    const travel: KeyringDirectoryEntry = {
      keyringId: 'id_travel',
      words: [],
      label: 'Travel test',
      setupState: NookKeyringSetupState.Established,
      pendingJoin: false,
      keyKind: KeyringKeyKind.Passkey,
      localAccess: NookKeyringLocalAccessKind.CurrentBrowser,
      members: [
        member('browser', DeviceAccessProtectionKind.PasskeyAntiHacker),
      ],
      vaults: [vaultAccess('store_t', 'Trip')],
    }
    const storedPersonal: KeyringDirectoryEntry = {
      ...personal,
      setupState: NookKeyringSetupState.Established,
      pendingJoin: false,
      localAccess: NookKeyringLocalAccessKind.ThisBrowser,
    }
    const twoKeyrings: KeyringCardSource = {
      keyrings: [storedPersonal, travel],
      localVaults: [
        { storeId: 'store_a', label: 'Personal vault' },
        { storeId: 'store_t', label: 'Trip' },
        { storeId: 'store_new', label: 'Fresh' },
      ],
      currentLogVaults: ['store_t', 'store_away'],
      awayVaultNames: new Map(),
      openStoreId: 'store_t',
      authenticated: true,
      keyringUnlocked: true,
    }

    const owned = new KeyringCardProjection(twoKeyrings).currentStoreIds

    expect([...owned].sort()).toEqual(['store_away', 'store_new', 'store_t'])
    expect(owned.has('store_a')).toBe(false)
  })

  test('owns nothing while no keyring is in use here', () => {
    const noCurrent: KeyringCardSource = {
      keyrings: [work],
      localVaults: [{ storeId: 'store_w', label: 'Acme' }],
      currentLogVaults: [],
      awayVaultNames: new Map(),
      openStoreId: '',
      authenticated: false,
      keyringUnlocked: false,
    }

    expect(new KeyringCardProjection(noCurrent).currentStoreIds.size).toBe(0)
  })
})
