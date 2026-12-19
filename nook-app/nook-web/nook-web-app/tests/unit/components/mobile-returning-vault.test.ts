import { fireEvent, render, waitFor, within } from '@testing-library/svelte'
import { tick } from 'svelte'
import { afterEach, expect, test, vi } from 'vitest'
import {
  DeviceProtectionStatus,
  KeyringKeyKind,
  NookKeyringLocalAccessKind,
  NookKeyringSetupState,
  NookLocalVaultUnlockState,
  VaultApplication,
  SentinelVaultUnlockState,
} from '$app-wasm'
import { ok } from 'neverthrow'
import {
  DeviceProtectionActions,
  DeviceProtectionActionOutcome,
} from '$lib/vault/device-protection.svelte'
import { LockedKeyringSwitch } from '$lib/components/keyrings/keyring-switch'
import { KeyringActionOutcome } from '$lib/vault/keyring-control.svelte'
import {
  ExtensionConnectIntentKind,
  type ExtensionConnectIntent,
} from '$lib/app/route-state'
import { ExtensionConnectScope } from '$lib/extension/connect'
import { ExtensionConnectFollowKind } from '$web-shared/extension/extension-connect-progress'
import { ColorMode } from '$lib/app/theme'
import AppHeader from '$lib/components/app/AppHeader.svelte'
import { WelcomeHeader } from '$lib/components/app/welcome-header.svelte'
import LoginGate from '$lib/components/LoginGate.svelte'
import { UnknownDashboardText } from '$lib/components/devices-access-dashboard-state'
import {
  KeyringDirectoryLoadKind,
  KeyringDirectorySelectionKind,
} from '$lib/components/devices-access/keyring-directory-view'
import { COMPACT_VIEWPORT } from '$lib/extension/installation-environment'
import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { en } from '../../fixtures/locales'

const initialUrl = window.location.href

afterEach(() => {
  vi.restoreAllMocks()
  window.history.replaceState({}, '', initialUrl)
})

function returning({
  stores = ['personal'],
  selected = '',
  listed = stores,
  compact = true,
  width = compact ? 390 : 1280,
  path = '/vault',
  protection = DeviceProtectionStatus.Passkey,
  extensionConnectRequest,
}: {
  stores?: string[]
  selected?: string
  listed?: string[]
  compact?: boolean
  width?: number
  path?: string
  protection?: DeviceProtectionStatus
  extensionConnectRequest?: ExtensionConnectIntent
} = {}) {
  window.history.replaceState({}, '', path)
  const media = window.matchMedia.bind(window)
  const viewport = media(COMPACT_VIEWPORT)
  const phone = media('(width < 40rem)')
  const compactMatch = vi
    .spyOn(viewport, 'matches', 'get')
    .mockReturnValue(width < 768)
  vi.spyOn(phone, 'matches', 'get').mockReturnValue(width < 640)
  vi.spyOn(window, 'matchMedia').mockImplementation((query) => {
    if (query === COMPACT_VIEWPORT) return viewport
    if (query === phone.media) return phone
    return media(query)
  })
  const leaveCompact = () => {
    compactMatch.mockReturnValue(false)
    viewport.dispatchEvent(new Event('change'))
  }
  const header = new WelcomeHeader()
  const context = new Map([[WelcomeHeader, header]])
  const vault = VaultStateTestFixture.create()
  VaultStateTestFixture.runStorageImmediately(vault)
  vault.translations = JSON.stringify(en)
  vault.isInitializing = false
  // The browser's session lock lives in WASM session storage, unavailable in jsdom.
  vi.spyOn(vault, 'showLoginVaultPicker', 'get').mockReturnValue(
    stores.length > 1 && !selected,
  )
  vault.workspaceSection = WorkspaceSection.Vault
  vault.deviceProtectionStatus = protection
  vault.localVaultPresent = stores.length > 0
  vault.localVaults = stores.map((storeId) => ({
    storeId,
    label: storeId,
    lastUnlockedAt: '',
    unlockState: NookLocalVaultUnlockState.Unlocked,
    display_label: () => storeId,
    free: vi.fn(),
    [Symbol.dispose]: vi.fn(),
  }))
  if (selected) vault.selectLoginVault(selected)
  const keyringId = 'idn_personal'
  vault.keyringDirectory = {
    kind: KeyringDirectoryLoadKind.Ready,
    view: {
      selection: { kind: KeyringDirectorySelectionKind.Selected, keyringId },
      keyrings: [
        {
          keyringId,
          setupState: NookKeyringSetupState.Established,
          pendingJoin: false,
          keyKind: KeyringKeyKind.Passkey,
          localAccess: NookKeyringLocalAccessKind.CurrentBrowser,
          words: [],
          label: 'Personal keyring',
          members: [],
          vaults: listed.map((storeId) => ({
            storeId,
            label: storeId,
            verified: true,
            verifiedAt: new UnknownDashboardText(),
            lastLocalUpdateAt: new UnknownDashboardText(),
          })),
        },
      ],
    },
  }
  vi.spyOn(vault.keyringControl, 'loadSnapshot').mockResolvedValue(
    ok(KeyringActionOutcome.Completed),
  )
  vi.spyOn(vault, 'prepareLocalLogin').mockResolvedValue()
  vi.spyOn(vault, 'refreshSentinelUnlockStatus').mockResolvedValue(
    ok(SentinelVaultUnlockState.NotSentinel),
  )
  vi.spyOn(
    LockedKeyringSwitch.prototype,
    'loadProvidersOnceUnlocked',
  ).mockResolvedValue()
  const authorize = vi
    .spyOn(DeviceProtectionActions.prototype, 'unlockDeviceProtection')
    .mockImplementation(async () => {
      vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
      return DeviceProtectionActionOutcome.Ready
    })
  const choose = vi
    .spyOn(vault, 'chooseLoginVault')
    .mockImplementation(async (storeId) => {
      vault.selectLoginVault(storeId)
      vault.openActiveVault(storeId)
      return true
    })
  const open = vi.fn(() => {
    expect(vault.errorMsg).toBe('')
  })
  const unlock = vi.fn()
  const mountHeader = () =>
    render(AppHeader, {
      context,
      props: {
        vault,
        colorMode: ColorMode.Light,
        shellWidth: '',
        legalPageOpen: false,
        logsPage: false,
        extensionConnectRoute: false,
        workspaceAvailable: false,
        onNavigateHome: vi.fn(),
        onToggleColorMode: vi.fn(),
      },
    })
  const view = render(LoginGate, {
    context,
    props: {
      vault,
      appKind: VaultApplication.Simple,
      ...(extensionConnectRequest ? { extensionConnectRequest } : {}),
      loginSetup: vault.loginSetup,
      isVerifying: false,
      isInitializing: false,
      onUnlock: unlock,
      onUnlockOnCard: open,
      onBeginSetup: vi.fn(),
      onCancelSetup: vi.fn(),
      onCreateDeviceVault: vi.fn(),
      onStartSentinelGenesis: vi.fn(),
    },
  })
  return {
    vault,
    view,
    open,
    unlock,
    choose,
    authorize,
    mountHeader,
    leaveCompact,
    header,
  }
}

test('returning on a phone waits for Unlock and lets the user retry after cancellation', async () => {
  const { vault, view, open, unlock, authorize, choose } = returning({
    selected: 'personal',
  })
  const button = await view.findByTestId('mobile-returning-unlock')
  expect(open).not.toHaveBeenCalled()
  expect(unlock).not.toHaveBeenCalled()
  expect(authorize).not.toHaveBeenCalled()
  authorize.mockImplementationOnce(async () => {
    vault.errorMsg = en.first_run.unlock_device_read_failed
    return DeviceProtectionActionOutcome.Incomplete
  })
  await fireEvent.click(button)
  expect(
    await view.findByText(en.first_run.unlock_device_read_failed),
  ).toBeTruthy()
  expect(open).not.toHaveBeenCalled()
  expect(choose).not.toHaveBeenCalled()
  await fireEvent.click(view.getByTestId('mobile-returning-unlock'))
  await waitFor(() => expect(open).toHaveBeenCalledOnce())
  expect(authorize).toHaveBeenCalledTimes(2)
  expect(choose).toHaveBeenCalledExactlyOnceWith('personal')
  expect(window.location.pathname).toBe('/vault')
})

test('an unlocked keyring waits for Open and keeps the selected second vault', async () => {
  const { view, open, choose, vault } = returning({
    stores: ['first', 'work'],
    selected: 'work',
    path: '/identities',
    protection: DeviceProtectionStatus.Unlocked,
  })
  const action = await view.findByTestId('mobile-returning-open')
  expect(open).not.toHaveBeenCalled()
  expect(view.queryByTestId('mobile-returning-unlock')).toBeFalsy()
  await fireEvent.click(action)
  await waitFor(() => expect(open).toHaveBeenCalledOnce())
  expect(choose).toHaveBeenCalledExactlyOnceWith('work')
  expect(vault.selectedLoginVault).toMatchObject({ storeId: 'work' })
  expect(window.location.pathname).toBe('/vault')
})

test('several local vaults without a selection require an explicit choice', async () => {
  const { view, open, choose } = returning({ stores: ['first', 'work'] })
  await view.findByTestId('mobile-returning-vault')
  expect(open).not.toHaveBeenCalled()
  expect(choose).not.toHaveBeenCalled()
  expect(view.queryByTestId('mobile-returning-unlock')).toBeFalsy()
  await fireEvent.click(view.getByTestId('mobile-returning-switch'))
  await fireEvent.click(await view.findByRole('button', { name: 'work' }))
  expect(choose).not.toHaveBeenCalled()
  expect(open).not.toHaveBeenCalled()
  await fireEvent.click(await view.findByTestId('mobile-returning-unlock'))
  await waitFor(() => expect(open).toHaveBeenCalledOnce())
  expect(choose).toHaveBeenCalledExactlyOnceWith('work')
})

test('a failed vault selection cannot open the previous vault', async () => {
  const { view, open, choose, authorize } = returning({
    protection: DeviceProtectionStatus.Unlocked,
  })
  choose.mockResolvedValueOnce(false)
  const action = await view.findByTestId('mobile-returning-open')
  await fireEvent.click(action)
  expect(choose).toHaveBeenCalledExactlyOnceWith('personal')
  expect(open).not.toHaveBeenCalled()
  expect(authorize).not.toHaveBeenCalled()
  await fireEvent.click(action)
  await waitFor(() => expect(open).toHaveBeenCalledOnce())
})

test('a session change during authorization prevents a late vault open', async () => {
  const { view, vault, open, choose, authorize } = returning()
  authorize.mockImplementationOnce(async () => {
    vault.sessionEpoch += 1
    vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    return DeviceProtectionActionOutcome.Ready
  })
  await fireEvent.click(await view.findByTestId('mobile-returning-unlock'))
  expect(authorize).toHaveBeenCalledExactlyOnceWith({
    initializeSession: false,
  })
  expect(choose).not.toHaveBeenCalled()
  expect(open).not.toHaveBeenCalled()
})

test('a remote grant leaves the selected local vault available alongside management', async () => {
  const { view, open, authorize, mountHeader } = returning({
    listed: ['personal', 'remote'],
    selected: 'personal',
  })
  expect(await view.findByTestId('mobile-returning-unlock')).toBeTruthy()
  mountHeader()
  expect(view.queryByTestId('mobile-returning-switch')).toBeFalsy()
  await fireEvent.click(view.getByTestId('header-mobile-tools-btn'))
  await fireEvent.click(await view.findByTestId('mobile-returning-manage-all'))
  expect(await view.findByTestId('keyrings-hub')).toBeTruthy()
  await fireEvent.click(view.getByTestId('mobile-returning-back'))
  await waitFor(() =>
    expect(document.activeElement).toBe(
      view.getByTestId('mobile-returning-manage-all'),
    ),
  )
  await fireEvent.click(view.getByTestId('mobile-page-back'))
  expect(await view.findByTestId('mobile-returning-unlock')).toBeTruthy()
  expect(authorize).not.toHaveBeenCalled()
  expect(open).not.toHaveBeenCalled()
})

function additionalKeyring(pendingJoin: boolean) {
  const fixture = returning({ selected: 'personal' })
  const { vault } = fixture
  const directory = vault.keyringDirectory
  if (directory.kind !== KeyringDirectoryLoadKind.Ready)
    throw new Error('Missing test directory')
  const [current] = directory.view.keyrings
  if (!current) throw new Error('Missing current keyring')
  vault.keyringDirectory = {
    ...directory,
    view: {
      ...directory.view,
      keyrings: [
        {
          ...current,
          keyringId: 'idn_join',
          label: 'Other keyring',
          localAccess: pendingJoin
            ? NookKeyringLocalAccessKind.OtherInstallation
            : NookKeyringLocalAccessKind.ThisBrowser,
          pendingJoin,
          setupState: pendingJoin
            ? NookKeyringSetupState.Provisional
            : NookKeyringSetupState.Established,
          vaults: [],
        },
        current,
      ],
    },
  }
  fixture.mountHeader()
  return fixture
}

test('inactive keys are under Advanced and never offered as another vault', async () => {
  const { view, authorize, choose } = additionalKeyring(false)
  await view.findByTestId('mobile-returning-unlock')
  expect(view.queryByTestId('mobile-returning-switch')).toBeFalsy()
  await fireEvent.click(view.getByTestId('header-mobile-tools-btn'))
  const option = view.getByTestId('mobile-returning-keyring-option')
  expect(option.closest('details')?.open).toBe(false)
  await fireEvent.click(view.getByTestId('mobile-returning-separate'))
  expect(option.closest('details')?.open).toBe(true)
  expect(option.textContent).toContain('Other keyring')
  expect(choose).not.toHaveBeenCalled()
  expect(authorize).not.toHaveBeenCalled()
})

test('an unrelated provisional join remains manageable without blocking the current local vault', async () => {
  const { view, authorize, open, choose } = additionalKeyring(true)
  await fireEvent.click(await view.findByTestId('header-mobile-tools-btn'))
  expect(view.getByTestId('mobile-returning-manage-all')).toBeTruthy()
  expect(view.queryByTestId('mobile-returning-keyring-option')).toBeFalsy()
  await fireEvent.click(view.getByTestId('mobile-page-back'))
  await fireEvent.click(await view.findByTestId('mobile-returning-unlock'))
  await waitFor(() => expect(open).toHaveBeenCalledOnce())
  expect(authorize).toHaveBeenCalledOnce()
  expect(choose).toHaveBeenCalledExactlyOnceWith('personal')
})

test('only remote grants leave the recovery routes in the hub', async () => {
  const { view, open } = returning({ stores: [], listed: ['remote'] })
  expect(await view.findByTestId('keyrings-hub')).toBeTruthy()
  expect(view.queryByTestId('mobile-returning-vault')).toBeFalsy()
  expect(open).not.toHaveBeenCalled()
})

test('a pending extension request stays on the consent path', async () => {
  const { view, open, authorize } = returning({
    selected: 'personal',
    extensionConnectRequest: {
      kind: ExtensionConnectIntentKind.Requested,
      request: {
        follow: { kind: ExtensionConnectFollowKind.Unnamed },
        deviceId: 'device-1',
        devicePublicKey: 'device-key',
        deviceSigningPublicKey: 'signing-key',
        extensionRuntimeId: 'extension-1',
        deviceLabel: 'Nook Extension',
        scopes: [ExtensionConnectScope.VaultAccess],
      },
    },
  })
  expect(await view.findByTestId('extension-request-panel')).toBeTruthy()
  expect(view.queryByTestId('mobile-returning-vault')).toBeFalsy()
  expect(authorize).not.toHaveBeenCalled()
  expect(open).not.toHaveBeenCalled()
})

test.each([
  { compact: false, path: '/vault' },
  { compact: true, path: '/identity/keys' },
])(
  'keeps the standard login path on $path with compact=$compact',
  async (options) => {
    const { view, open } = returning({ ...options, selected: 'personal' })
    expect(await view.findByTestId('keyrings-hub')).toBeTruthy()
    expect(view.queryByTestId('mobile-returning-vault')).toBeFalsy()
    expect(open).not.toHaveBeenCalled()
  },
)

test.each([390, 640, 767])(
  'one local vault has only Unlock and keeps tools in the header at %ipx',
  async (width) => {
    const { view, mountHeader, authorize, choose, open } = returning({
      width,
      selected: 'personal',
    })
    mountHeader()
    const home = within(await view.findByTestId('mobile-returning-vault'))
    expect(home.getAllByRole('button')).toEqual([
      home.getByTestId('mobile-returning-unlock'),
    ])
    const tools = view.getByTestId('header-mobile-tools-btn')
    expect(tools.getAttribute('aria-label')).toBe(en.settings.more_options)
    await fireEvent.click(tools)
    const page = within(await view.findByTestId('header-mobile-tools'))
    expect(view.queryByRole('dialog')).toBeFalsy()
    expect(view.queryByTestId('mobile-returning-unlock')).toBeFalsy()
    expect(page.queryByTestId('mobile-returning-manage-all')).toBeFalsy()
    expect(
      page.getByTestId('mobile-keyring-join').closest('details'),
    ).toBeFalsy()
    const separate = page.getByTestId('mobile-returning-separate')
    const details = page.getByTestId('mobile-keyring-create').closest('details')
    expect(details?.open).toBe(false)
    await fireEvent.click(separate)
    expect(details?.open).toBe(true)
    await fireEvent.click(page.getByTestId('mobile-page-back'))
    await waitFor(() =>
      expect(document.activeElement).toBe(
        view.getByTestId('header-mobile-tools-btn'),
      ),
    )
    expect(view.getByTestId('mobile-returning-unlock')).toBeTruthy()
    expect(open).not.toHaveBeenCalled()
    expect(choose).not.toHaveBeenCalled()
    expect(authorize).not.toHaveBeenCalled()
  },
)

test('recovery Back restores the direct header action and Escape closes its page', async () => {
  const { view, mountHeader, authorize, open } = returning({
    width: 708,
    selected: 'personal',
  })
  mountHeader()
  await fireEvent.click(await view.findByTestId('header-mobile-tools-btn'))
  await fireEvent.click(view.getByTestId('mobile-keyring-join'))
  expect(view.queryByTestId('header-mobile-tools')).toBeFalsy()
  expect(view.queryByRole('dialog')).toBeFalsy()
  await fireEvent.click(view.getByTestId('login-back-to-get-started'))
  await waitFor(() =>
    expect(document.activeElement).toBe(
      view.getByTestId('mobile-keyring-join'),
    ),
  )
  await fireEvent.keyDown(window, { key: 'Escape' })
  await waitFor(() =>
    expect(document.activeElement).toBe(
      view.getByTestId('header-mobile-tools-btn'),
    ),
  )
  expect(authorize).not.toHaveBeenCalled()
  expect(open).not.toHaveBeenCalled()
})

async function recoveringBeforeDirectoryRefresh() {
  const fixture = returning({
    selected: 'personal',
    protection: DeviceProtectionStatus.Unlocked,
  })
  const { vault, view, mountHeader } = fixture
  const established = vault.keyringDirectory
  if (established.kind !== KeyringDirectoryLoadKind.Ready)
    throw new Error('Missing test directory')
  mountHeader()
  vault.keyringRecoveryOpen = true
  vault.keyringDirectory = {
    ...established,
    view: {
      ...established.view,
      keyrings: established.view.keyrings.map((entry) => ({
        ...entry,
        setupState: NookKeyringSetupState.Provisional,
      })),
    },
  }
  await fireEvent.click(await view.findByTestId('login-back-to-get-started'))
  expect(vault.keyringRecoveryOpen).toBe(false)
  expect(view.queryByTestId('header-mobile-tools')).toBeFalsy()
  const publish = async () => {
    vault.keyringDirectory = { ...established, view: { ...established.view } }
    await tick()
  }
  return { ...fixture, publish }
}

test('recovery Back waits for the established local directory before reopening and focusing recovery', async () => {
  const { view, publish, authorize, choose, open } =
    await recoveringBeforeDirectoryRefresh()
  await publish()
  const recovery = await view.findByTestId('mobile-keyring-join')
  await waitFor(() => expect(document.activeElement).toBe(recovery))
  expect(view.getByTestId('header-mobile-tools').contains(recovery)).toBe(true)
  expect(view.queryByRole('dialog')).toBeFalsy()
  expect(authorize).not.toHaveBeenCalled()
  expect(choose).not.toHaveBeenCalled()
  expect(open).not.toHaveBeenCalled()
})

test.each(['session', 'desktop', 'help', 'popstate', 'pointerdown', 'keydown'])(
  '%s before directory refresh cancels recovery focus restoration',
  async (reason) => {
    const { vault, view, header, leaveCompact, publish, authorize, open } =
      await recoveringBeforeDirectoryRefresh()
    if (reason === 'session') vault.sessionEpoch += 1
    if (reason === 'desktop') leaveCompact()
    if (reason === 'help') vault.helpOpen = true
    if (reason === 'popstate')
      window.dispatchEvent(new PopStateEvent('popstate'))
    if (reason === 'pointerdown') await fireEvent.pointerDown(document.body)
    if (reason === 'keydown')
      await fireEvent.keyDown(document.body, { key: 'Tab' })
    await tick()
    await publish()
    if (reason === 'help') {
      vault.helpOpen = false
      await tick()
    }
    await view.findByTestId(
      reason === 'desktop' ? 'keyrings-hub' : 'mobile-returning-open',
    )
    expect(header.returningAction).toBe('')
    expect(header.returningToolsOpen).toBe(false)
    expect(view.queryByTestId('mobile-keyring-join')).toBeFalsy()
    expect(authorize).not.toHaveBeenCalled()
    expect(open).not.toHaveBeenCalled()
  },
)

test('resizing to desktop clears returning actions and leaves the locked workspace intact', async () => {
  const { view, mountHeader, leaveCompact, header, authorize } = returning({
    width: 767,
  })
  mountHeader()
  await fireEvent.click(await view.findByTestId('header-mobile-tools-btn'))
  expect(view.getByTestId('mobile-keyring-join')).toBeTruthy()
  leaveCompact()
  expect(await view.findByTestId('keyrings-hub')).toBeTruthy()
  expect(view.queryByTestId('header-mobile-tools')).toBeFalsy()
  expect(view.queryByTestId('mobile-keyring-join')).toBeFalsy()
  expect(header.compact).toBe(false)
  expect(header.returningTools).toBe(false)
  header.openReturningTools()
  expect(header.returningToolsOpen).toBe(false)
  expect(authorize).not.toHaveBeenCalled()
})

test('with a selected vault, Switch vault only lists available local vaults', async () => {
  const { view, mountHeader, authorize, choose } = returning({
    stores: ['personal', 'work'],
    selected: 'work',
  })
  mountHeader()
  await fireEvent.click(
    await view.findByRole('button', { name: en.common.switch_vault }),
  )
  const list = within(view.getByTestId('mobile-returning-sheet'))
  expect(list.getAllByTestId('mobile-returning-vault-option')).toHaveLength(2)
  expect(view.queryByRole('dialog')).toBeFalsy()
  expect(list.queryByTestId('mobile-keyring-join')).toBeFalsy()
  expect(list.queryByTestId('mobile-keyring-create')).toBeFalsy()
  await fireEvent.click(list.getByTestId('mobile-page-back'))
  await waitFor(() =>
    expect(document.activeElement).toBe(
      view.getByTestId('mobile-returning-switch'),
    ),
  )
  expect(authorize).not.toHaveBeenCalled()
  expect(choose).not.toHaveBeenCalled()
})

test('a changed session does not inherit open returning tools', async () => {
  const { vault, view, mountHeader, authorize } = returning()
  mountHeader()
  await fireEvent.click(await view.findByTestId('header-mobile-tools-btn'))
  expect(view.getByTestId('mobile-keyring-join')).toBeTruthy()
  vault.sessionEpoch += 1
  expect(await view.findByTestId('mobile-returning-unlock')).toBeTruthy()
  expect(view.queryByTestId('header-mobile-tools')).toBeFalsy()
  expect(authorize).not.toHaveBeenCalled()
})

test('Back from a new vault returns to its header action without opening the current vault', async () => {
  const { view, mountHeader, open, choose } = returning({
    width: 708,
    selected: 'personal',
    protection: DeviceProtectionStatus.Unlocked,
  })
  mountHeader()
  await fireEvent.click(await view.findByTestId('header-mobile-tools-btn'))
  await fireEvent.click(view.getByTestId('mobile-returning-create-vault'))
  expect(view.getByTestId('login-new-vault-panel')).toBeTruthy()
  expect(view.queryByRole('dialog')).toBeFalsy()
  await fireEvent.click(view.getByTestId('login-new-vault-close'))
  await waitFor(() =>
    expect(document.activeElement).toBe(
      view.getByTestId('mobile-returning-create-vault'),
    ),
  )
  expect(choose).not.toHaveBeenCalled()
  expect(open).not.toHaveBeenCalled()
})

test('a session change drops the open chooser and its unconfirmed vault choice', async () => {
  const { view, vault, choose, authorize } = returning({
    stores: ['personal', 'work'],
    selected: 'personal',
  })
  await fireEvent.click(await view.findByTestId('mobile-returning-switch'))
  await fireEvent.click(view.getByRole('button', { name: 'work' }))
  expect(view.getByRole('heading', { name: 'work' })).toBeTruthy()
  await fireEvent.click(view.getByTestId('mobile-returning-switch'))
  expect(view.getByTestId('mobile-returning-sheet')).toBeTruthy()
  vault.sessionEpoch += 1
  expect(await view.findByRole('heading', { name: 'personal' })).toBeTruthy()
  expect(view.queryByTestId('mobile-returning-sheet')).toBeFalsy()
  expect(choose).not.toHaveBeenCalled()
  expect(authorize).not.toHaveBeenCalled()
})
