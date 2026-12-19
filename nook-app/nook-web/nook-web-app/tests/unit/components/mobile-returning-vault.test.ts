import { fireEvent, render, waitFor } from '@testing-library/svelte'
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
  path = '/vault',
  protection = DeviceProtectionStatus.Passkey,
  extensionConnectRequest,
}: {
  stores?: string[]
  selected?: string
  listed?: string[]
  compact?: boolean
  path?: string
  protection?: DeviceProtectionStatus
  extensionConnectRequest?: ExtensionConnectIntent
} = {}) {
  window.history.replaceState({}, '', path)
  const viewport = window.matchMedia(COMPACT_VIEWPORT)
  vi.spyOn(viewport, 'matches', 'get').mockReturnValue(compact)
  vi.spyOn(window, 'matchMedia').mockReturnValue(viewport)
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
  const view = render(LoginGate, {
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
  })
  return { vault, view, open, unlock, choose, authorize }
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
  const { view, open, authorize } = returning({
    listed: ['personal', 'remote'],
    selected: 'personal',
  })
  expect(await view.findByTestId('mobile-returning-unlock')).toBeTruthy()
  await fireEvent.click(view.getByTestId('mobile-returning-switch'))
  await fireEvent.click(await view.findByTestId('mobile-returning-manage-all'))
  expect(await view.findByTestId('keyrings-hub')).toBeTruthy()
  await fireEvent.click(view.getByTestId('mobile-returning-back'))
  expect(await view.findByTestId('mobile-returning-unlock')).toBeTruthy()
  expect(authorize).not.toHaveBeenCalled()
  expect(open).not.toHaveBeenCalled()
})

test('an unrelated provisional join does not block the current local vault', async () => {
  const { vault, view, authorize, open, choose } = returning({
    selected: 'personal',
  })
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
          localAccess: NookKeyringLocalAccessKind.OtherInstallation,
          pendingJoin: true,
          setupState: NookKeyringSetupState.Provisional,
          vaults: [],
        },
        current,
      ],
    },
  }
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

test('a single vault offers a separate options page without repeating the vault as a choice', async () => {
  const { view, open, authorize, choose } = returning({ selected: 'personal' })
  const options = await view.findByTestId('mobile-returning-switch')
  expect(options.textContent).toContain(en.settings.more_options)
  await fireEvent.click(options)
  expect(view.queryByRole('dialog')).toBeFalsy()
  expect(view.queryByTestId('mobile-returning-vault-option')).toBeFalsy()
  expect(view.queryByTestId('mobile-returning-unlock')).toBeFalsy()
  expect(document.activeElement).toBe(view.getByTestId('mobile-page-title'))
  expect(view.queryByTestId('mobile-returning-manage-all')).toBeFalsy()
  const separate = view.getByTestId('mobile-returning-separate')
  const details = view.getByTestId('mobile-keyring-create').closest('details')
  expect(details?.open).toBe(false)
  await fireEvent.click(separate)
  expect(details?.open).toBe(true)
  await fireEvent.click(view.getByTestId('mobile-page-back'))
  expect(view.getByTestId('mobile-returning-unlock')).toBeTruthy()
  expect(open).not.toHaveBeenCalled()
  expect(choose).not.toHaveBeenCalled()
  expect(authorize).not.toHaveBeenCalled()
})

test('phone recovery returns to the options page with focus on its original action', async () => {
  const { view, authorize, open } = returning({ selected: 'personal' })
  await fireEvent.click(await view.findByTestId('mobile-returning-switch'))
  await fireEvent.click(view.getByTestId('mobile-keyring-join'))
  expect(view.queryByRole('dialog')).toBeFalsy()
  await fireEvent.click(view.getByTestId('login-back-to-get-started'))
  await waitFor(() =>
    expect(document.activeElement).toBe(
      view.getByTestId('mobile-keyring-join'),
    ),
  )
  expect(authorize).not.toHaveBeenCalled()
  expect(open).not.toHaveBeenCalled()
})
