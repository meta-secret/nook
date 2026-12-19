import { expectDiagramTitle } from './setup-diagram-title'
import { fireEvent, render, waitFor, within } from '@testing-library/svelte'
import { tick } from 'svelte'
import { Deferred, Effect } from 'effect'
import GuidedDeviceUnlock from '$lib/components/login/GuidedDeviceUnlock.svelte'
import { en } from '../../fixtures/locales'
import { test, expect, vi } from 'vitest'
import {
  assess_keyring_health,
  DeviceProtectionStatus,
  NookBrowserExtensionInstallation,
  NookBrowserExtensionMembership,
  NookKeyringLocalAccessKind,
  NookKeyringSetupState,
  VaultApplication,
  NookLocalVaultUnlockState,
  KeyringKeyKind,
} from '$app-wasm'
import { KeyringControlViewKind } from '$lib/vault/keyring-control.svelte'
import type { KeyringVaultView } from '$app-wasm'
import { LockedKeyringSwitch } from '$lib/components/keyrings/keyring-switch'
import { UnknownDashboardText } from '$lib/components/devices-access-dashboard-state'
import LoginGate from '$lib/components/LoginGate.svelte'
import {
  KeyringDirectoryLoadKind,
  KeyringDirectorySelectionKind,
} from '$lib/components/devices-access/keyring-directory-view'
import { FirstRunStage, WorkspaceSection } from '$lib/vault/state/ui.svelte'
import { DeviceProtectionActions } from '$lib/vault/device-protection.svelte'
import { FirstRunActions } from '$lib/vault/first-run'
import { FirstRunKeyring } from '$lib/vault/first-run-keyring.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

function renderReturningDevice(
  vaults: KeyringVaultView[],
  section = WorkspaceSection.Keyrings,
  setupState = NookKeyringSetupState.Established,
) {
  const vault = VaultStateTestFixture.create()
  vi.spyOn(vault, 'showLoginVaultPicker', 'get').mockReturnValue(false)
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  vault.isInitializing = false
  vault.workspaceSection = section
  const keyringId = 'idn_personal'
  vault.keyringDirectory = {
    kind: KeyringDirectoryLoadKind.Ready,
    view: {
      selection: { kind: KeyringDirectorySelectionKind.Selected, keyringId },
      keyrings: [
        {
          keyringId,
          setupState,
          pendingJoin: false,
          keyKind: KeyringKeyKind.NotOnThisBrowser,
          localAccess: NookKeyringLocalAccessKind.CurrentBrowser,
          words: [],
          label: 'Personal',
          vaults: [],
          members: [],
        },
      ],
    },
  }
  vault.keyringControl.view = {
    kind: KeyringControlViewKind.Ready,
    snapshot: {
      keyringId,
      keyringLabel: 'Personal',
      standing: 'member',
      members: [],
      devices: [],
      deviceCount: 1,
      creation: { state: 'Unavailable' },
      extensionOnThisDevice: 'notJoined',
      joinRequests: [],
      mounts: [],
      recoveryPassphrases: [],
      vaults,
    },
  }
  const onCreateDeviceVault = vi.fn()
  const onUnlockOnCard = vi.fn()
  const view = render(LoginGate, {
    vault,
    appKind: VaultApplication.Simple,
    loginSetup: vault.loginSetup,
    keyringHealth: assess_keyring_health(
      0,
      0,
      1,
      0,
      NookBrowserExtensionInstallation.NotOffered,
      NookBrowserExtensionMembership.NotJoined,
    ),
    isVerifying: false,
    isInitializing: false,
    onUnlock: vi.fn(),
    onUnlockOnCard,
    onBeginSetup: vi.fn(),
    onCancelSetup: vi.fn(),
    onCreateDeviceVault,
    onStartSentinelGenesis: vi.fn(),
  })

  return { view, vault, onCreateDeviceVault, onUnlockOnCard }
}

test('a protected key with no committed keyring resumes at the storage choice', async () => {
  const { vault, view } = renderReturningDevice(
    [],
    WorkspaceSection.Setup,
    NookKeyringSetupState.Provisional,
  )
  expect(view.queryByTestId('setup-resume-vault')).toBeFalsy()
  expect(view.getByTestId('first-run-storage-step')).toBeTruthy()
  await fireEvent.click(view.getByTestId('setup-start-cloud'))
  expect(vault.firstRun).toBe(FirstRunStage.Discover)
})

test('a reloaded provisional device enters storage before creating its first local vault', async () => {
  const { vault, view } = renderReturningDevice(
    [],
    WorkspaceSection.Setup,
    NookKeyringSetupState.Provisional,
  )
  expect(vault.firstRun).toBe(FirstRunStage.Off)
  const prepare = vi
    .spyOn(FirstRunKeyring.prototype, 'prepare')
    .mockResolvedValue(false)
  try {
    await fireEvent.click(view.getByTestId('setup-open-vault'))
    expect(prepare).toHaveBeenCalledTimes(1)
    expect(vault.firstRun).toBe(FirstRunStage.LocalVault)
  } finally {
    prepare.mockRestore()
  }
})

test('Back from storage returns to protected welcome and Create resumes without authentication', async () => {
  const { vault, view, onCreateDeviceVault } = renderReturningDevice(
    [],
    WorkspaceSection.Setup,
    NookKeyringSetupState.Provisional,
  )
  const register = vi.spyOn(
    DeviceProtectionActions.prototype,
    'setupDeviceProtection',
  )
  const unlock = vi.spyOn(
    DeviceProtectionActions.prototype,
    'unlockDeviceProtection',
  )
  try {
    await fireEvent.click(view.getByTestId('setup-local-back'))
    expect(vault.firstRun).toBe(FirstRunStage.Welcome)
    expect(vault.deviceProtectionStatus).toBe(DeviceProtectionStatus.Unlocked)
    expect(view.queryByTestId('setup-local-review-title')).toBeFalsy()
    expect(view.queryByTestId('device-protection-setup-btn')).toBeFalsy()
    expect(view.queryByTestId('device-protection-options-toggle')).toBeFalsy()
    const resume = await view.findByTestId('first-run-create-keyring-btn')
    await waitFor(() => expect(document.activeElement).toBe(resume))
    expect(
      view.getByRole('button', { name: en.first_run.create_my_vault }),
    ).toBe(resume)
    expect(resume.hasAttribute('aria-describedby')).toBe(false)
    expect(view.queryByText(en.first_run.first_device_path)).toBeFalsy()
    expect(view.getByTestId('welcome-returning')).toBeTruthy()
    await fireEvent.click(resume)
    expect(vault.firstRun).toBe(FirstRunStage.Storage)
    expect(view.getByTestId('first-run-storage-step')).toBeTruthy()
    expect(onCreateDeviceVault).not.toHaveBeenCalled()
    expect(register).not.toHaveBeenCalled()
    expect(unlock).not.toHaveBeenCalled()
  } finally {
    register.mockRestore()
    unlock.mockRestore()
  }
})

test('a protected provisional setup opens directly at sync', async () => {
  const { vault, view } = renderReturningDevice(
    [],
    WorkspaceSection.Setup,
    NookKeyringSetupState.Provisional,
  )
  expect(view.getByTestId('first-run-storage-step')).toBeTruthy()
  vault.firstRun = FirstRunStage.Welcome
  await tick()
  await fireEvent.click(view.getByTestId('first-run-create-keyring-btn'))
  expect(view.getByTestId('first-run-storage-step')).toBeTruthy()
})

test('setup resumes only the selected pending key beside an established keyring', async () => {
  const { vault, view } = renderReturningDevice(
    [],
    WorkspaceSection.Setup,
    NookKeyringSetupState.Provisional,
  )
  const directory = vault.keyringDirectory
  if (directory.kind !== KeyringDirectoryLoadKind.Ready)
    throw new Error('Missing test directory')
  const [current] = directory.view.keyrings
  if (!current) throw new Error('Missing test keyring')
  vault.keyringDirectory = {
    ...directory,
    view: {
      ...directory.view,
      keyrings: [
        {
          ...current,
          keyringId: 'idn_other',
          setupState: NookKeyringSetupState.Established,
          pendingJoin: false,
        },
        current,
      ],
    },
  }
  await tick()
  expect(view.getByTestId('first-run-storage-step')).toBeTruthy()
  vault.deviceProtectionStatus = DeviceProtectionStatus.Passkey
  await tick()
  expect(view.getByTestId('setup-unlock-device')).toBeTruthy()
  expect(view.queryByTestId('first-run-storage-step')).toBeFalsy()
})

test('switching locked keyrings leaves the previous keyring and its vault closed', async () => {
  const { vault, view, onUnlockOnCard, onCreateDeviceVault } =
    renderReturningDevice([])
  const change = vi
    .spyOn(LockedKeyringSwitch.prototype, 'use')
    .mockResolvedValue()
  const directory = vault.keyringDirectory
  if (directory.kind !== KeyringDirectoryLoadKind.Ready)
    throw new Error('Missing test directory')
  const [current] = directory.view.keyrings
  if (!current) throw new Error('Missing test keyring')
  vault.keyringDirectory = {
    ...directory,
    view: {
      ...directory.view,
      keyrings: [
        current,
        {
          ...current,
          keyringId: 'idn_other',
          label: 'Other keyring',
          localAccess: NookKeyringLocalAccessKind.ThisBrowser,
        },
      ],
    },
  }
  vault.deviceProtectionStatus = DeviceProtectionStatus.Passkey
  await tick()
  expect(view.getByTestId('keyring-unlock')).toBeTruthy()
  await fireEvent.click(view.getByTestId('keyring-switcher'))
  await fireEvent.click(view.getByRole('button', { name: /Other keyring/ }))
  expect(change).toHaveBeenCalledWith('idn_other')
  expect(onUnlockOnCard).not.toHaveBeenCalled()
  expect(onCreateDeviceVault).not.toHaveBeenCalled()
})

test('cloud setup unlocks the current keyring’s only local vault even when another keyring comes first', async () => {
  const { view, vault, onUnlockOnCard, onCreateDeviceVault } =
    renderReturningDevice([])
  const directory = vault.keyringDirectory
  if (directory.kind !== KeyringDirectoryLoadKind.Ready)
    throw new Error('Missing test directory')
  const [current] = directory.view.keyrings
  if (!current) throw new Error('Missing test keyring')
  const stores = ['other', 'mine']
  vault.localVaults = stores.map((storeId) => ({
    storeId,
    label: storeId,
    lastUnlockedAt: '',
    unlockState: NookLocalVaultUnlockState.Unlocked,
    display_label: () => storeId,
    free: vi.fn(),
    [Symbol.dispose]: vi.fn(),
  }))
  vault.keyringDirectory = {
    ...directory,
    view: {
      ...directory.view,
      keyrings: stores.map((storeId) => ({
        ...current,
        keyringId: storeId === 'mine' ? current.keyringId : 'idn_other',
        localAccess:
          storeId === 'mine'
            ? NookKeyringLocalAccessKind.CurrentBrowser
            : NookKeyringLocalAccessKind.ThisBrowser,
        vaults: [
          {
            storeId,
            label: storeId,
            verified: true,
            verifiedAt: new UnknownDashboardText(),
            lastLocalUpdateAt: new UnknownDashboardText(),
          },
        ],
      })),
    },
  }
  const select = vi
    .spyOn(vault, 'chooseLoginVault')
    .mockImplementation(async (storeId) => {
      vault.localVaultPresent = true
      vault.selectLoginVault(storeId)
      vault.openActiveVault(storeId)
      return true
    })
  await tick()
  const previous = window.location.href
  try {
    await fireEvent.click(view.getByTestId('keyring-protection-toggle'))
    await fireEvent.click(view.getByTestId('keyring-protection-action'))
    await waitFor(() => expect(onUnlockOnCard).toHaveBeenCalledOnce())
    expect(select).toHaveBeenCalledExactlyOnceWith('mine')
    expect(window.location.pathname + window.location.search).toBe(
      '/setup?step=cloud&from=keyring',
    )
    expect(onCreateDeviceVault).not.toHaveBeenCalled()
  } finally {
    window.history.replaceState({}, '', previous)
  }
})

test('a receiver sees its granted vault before the first local download', () => {
  const { view } = renderReturningDevice(
    [
      {
        storeId: 'store_existing',
        grantedToCurrentInstallation: true,
        membersMissingDek: [],
      },
    ],
    WorkspaceSection.Setup,
  )
  expect(view.queryByTestId('setup-resume-vault')).toBeFalsy()
  expect(view.getByTestId('keyring-vault-row')).toBeTruthy()
})

test('an opened management checklist survives the signed vault list arriving', async () => {
  const { view, vault } = renderReturningDevice([])
  const signed = vault.keyringControl.view
  vault.deviceProtectionStatus = DeviceProtectionStatus.Passkey
  vault.keyringControl.view = { kind: KeyringControlViewKind.Loading }
  await tick()
  expect(view.queryByTestId('setup-manage-vaults')).toBeFalsy()
  const card = view.getByTestId('keyring-card')

  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  await tick()
  const toggle = view.getByTestId('keyring-protection-toggle')
  // Unlocking keeps the checklist as the card's closed row.
  expect(toggle.getAttribute('aria-expanded')).toBe('false')
  await fireEvent.click(toggle)
  expect(toggle.getAttribute('aria-expanded')).toBe('true')
  const action = view.getByTestId('keyring-protection-action')
  vault.keyringControl.view = signed
  await tick()

  expect(view.getByTestId('keyring-card')).toBe(card)
  expect(view.getByTestId('keyring-protection-action')).toBe(action)
  expect(view.queryByTestId('setup-resume-vault')).toBeFalsy()
  expect(action.closest('[hidden]')).toBeFalsy()
})

test('a returning device can finish the vault it stopped short of creating', async () => {
  const { view, vault, onCreateDeviceVault } = renderReturningDevice(
    [],
    WorkspaceSection.Setup,
  )
  expect(view.queryByTestId('setup-manage-vaults')).toBeFalsy()
  expect(view.queryByTestId('keyring-card')).toBeFalsy()
  const progress = within(view.getByTestId('local-setup-progress'))
  expect(progress.getAllByRole('listitem')).toHaveLength(2)
  expect(
    progress.getByRole('listitem', { current: 'step' }).textContent,
  ).toContain(en.first_run.guide.choose_storage)
  vault.isInitializing = false
  expect(view.queryByTestId('setup-local-review-title')).toBeFalsy()
  const create = vi
    .spyOn(FirstRunActions.prototype, 'createFirstVault')
    .mockResolvedValue()
  await fireEvent.click(view.getByTestId('setup-resume-vault'))
  // The vault is created at once with the default name; no naming step.
  await waitFor(() => expect(create).toHaveBeenCalledOnce())
  expect(view.queryByRole('textbox')).toBeFalsy()
  expect(onCreateDeviceVault).not.toHaveBeenCalled()
})

test.each([
  DeviceProtectionStatus.Passkey,
  DeviceProtectionStatus.DevicePassphrase,
])(
  'locked setup waits for explicit unlock and guards repeated attempts with method %s',
  async (method) => {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(en)
    vault.deviceProtectionStatus = method
    vault.sessionExpiredByIdle = true
    const storage = vi.spyOn(vault, 'enqueueStorage')
    const pending = Effect.runSync(Deferred.make<void>())
    const onUnlock = vi.fn(() => Effect.runPromise(Deferred.await(pending)))
    const view = render(GuidedDeviceUnlock, {
      vault,
      isVerifying: false,
      isInitializing: false,
      onUnlock,
    })
    const passkey = method === DeviceProtectionStatus.Passkey
    const title = expectDiagramTitle(
      view.getByTestId('setup-unlock-diagram'),
      en.first_run.title,
    )
    const menu = view.getByTestId('keyring-more-options')
    expect(title.closest('.welcome-title-row')?.contains(menu)).toBe(true)
    expect(title.contains(menu)).toBe(false)
    expect(menu.getAttribute('aria-label')).toBe(en.settings.more_options)
    const principles = within(view.getByTestId('welcome-principles'))
    expect(
      principles.getByRole('heading', { name: en.first_run.device_keys_title }),
    ).toBeTruthy()
    expect(
      principles.getByRole('heading', {
        name: en.first_run.encrypted_sync_title,
      }),
    ).toBeTruthy()
    if (passkey) {
      const passwordless = within(view.getByTestId('welcome-passwordless'))
      expect(
        passwordless.getByRole('heading', {
          name: en.first_run.passwordless_login,
        }),
      ).toBeTruthy()
      expect(
        passwordless.getByText(en.first_run.passwordless_description),
      ).toBeTruthy()
      expect(view.queryByTestId('welcome-device-passphrase')).toBeFalsy()
    } else {
      // Five remembered words are not described as passwordless.
      const devicePassphrase = within(
        view.getByTestId('welcome-device-passphrase'),
      )
      expect(
        devicePassphrase.getByRole('heading', {
          name: en.device_protection.device_passphrase_title,
        }),
      ).toBeTruthy()
      expect(
        devicePassphrase.getByText(en.first_run.device_passphrase_hint),
      ).toBeTruthy()
      expect(view.queryByTestId('welcome-passwordless')).toBeFalsy()
      expect(
        principles.queryByText(en.first_run.passwordless_login),
      ).toBeFalsy()
    }
    const unlock = view.getByRole('button', { name: en.login.unlock_btn })
    expect(unlock.hasAttribute('aria-describedby')).toBe(false)
    await waitFor(() => expect(document.activeElement).toBe(unlock))
    expect(view.getByTestId('login-session-expired').textContent).toContain(
      en.session.expired_idle,
    )
    const fingerprint = () =>
      unlock.querySelector('.lucide-fingerprint-pattern')
    expect(Boolean(fingerprint())).toBe(passkey)
    const diagram = view.getByTestId('setup-unlock-diagram')
    expect(diagram.querySelector('[aria-current]')).toBeFalsy()
    await fireEvent.click(
      within(diagram).getByText(en.first_run.guide.my_device),
    )
    expect(storage).not.toHaveBeenCalled()
    expect(onUnlock).not.toHaveBeenCalled()
    await fireEvent.click(unlock)
    expect(unlock.hasAttribute('disabled')).toBe(true)
    expect(unlock.textContent).toContain(en.login.unlocking)
    expect(fingerprint()).toBeFalsy()
    await fireEvent.click(unlock)
    expect(onUnlock).toHaveBeenCalledOnce()
    vault.errorMsg = en.first_run.unlock_device_read_failed
    Effect.runSync(Deferred.succeed(pending, void 0))
    await waitFor(() => expect(unlock.hasAttribute('disabled')).toBe(false))
    expect(view.getByTestId('setup-unlock-error').textContent).toContain(
      vault.errorMsg,
    )
    expect(Boolean(fingerprint())).toBe(passkey)
    expect(view.getByTestId('setup-unlock-diagram')).toBe(diagram)
    expect(onUnlock).toHaveBeenCalledOnce()
  },
)

test('focuses the one unlock action without showing stored names or stale errors', async () => {
  const focus = vi.spyOn(HTMLElement.prototype, 'focus')
  try {
    const { view, vault } = renderReturningDevice([], WorkspaceSection.Setup)
    vault.errorMsg = 'Private message from the previous session'
    vault.deviceProtectionStatus = DeviceProtectionStatus.Passkey
    await tick()
    const unlock = view.getByTestId('setup-unlock-device')
    expect(view.queryByTestId('local-setup-progress')).toBeFalsy()
    await waitFor(() => expect(document.activeElement).toBe(unlock))
    // Programmatic focus must not paint the keyboard ring for pointer users.
    const unlockFocus = focus.mock.contexts.indexOf(unlock)
    expect(unlockFocus).toBeGreaterThanOrEqual(0)
    expect(focus.mock.calls[unlockFocus]).toEqual([{ focusVisible: false }])
    expect(view.queryByTestId('keyring-card')).toBeFalsy()
    expect(view.queryByText('Personal')).toBeFalsy()
    expect(view.queryByText(vault.errorMsg)).toBeFalsy()
    expect(view.queryByTestId('setup-resume-vault')).toBeFalsy()
  } finally {
    focus.mockRestore()
  }
})

test('holds a local setup private before its protection method is known and can retry a failed read', async () => {
  const { view, vault } = renderReturningDevice([], WorkspaceSection.Setup)
  vault.translations = JSON.stringify(en)
  vault.localVaultPresent = true
  vault.deviceProtectionStatus = DeviceProtectionStatus.Loading
  await tick()
  const screen = view.getByTestId('setup-locked-device')
  expect(view.queryByTestId('keyring-card')).toBeFalsy()
  expect(screen.querySelector('[role="status"]')).toBeTruthy()
  const undetermined = () => {
    expect(
      within(screen).getByRole('heading', {
        level: 1,
        name: en.first_run.title,
      }),
    ).toBeTruthy()
    const principles = within(view.getByTestId('welcome-principles'))
    expect(principles.getAllByRole('heading')).toHaveLength(2)
    expect(
      principles.getByRole('heading', { name: en.first_run.device_keys_title }),
    ).toBeTruthy()
    expect(view.queryByTestId('welcome-passwordless')).toBeFalsy()
    expect(view.queryByTestId('welcome-device-passphrase')).toBeFalsy()
  }
  undetermined()
  expect(view.queryByTestId('setup-unlock-device')).toBeFalsy()
  vault.isInitializing = false
  vault.deviceProtectionStatus = DeviceProtectionStatus.Error
  const retry = vi.spyOn(vault, 'init').mockResolvedValue()
  await tick()
  expect(screen.querySelector('[role="alert"]')).toBeTruthy()
  const button = within(screen).getByRole('button', {
    name: en.first_run.connect_retry,
  })
  expect(screen.querySelector('.lucide-fingerprint-pattern')).toBeFalsy()
  undetermined()
  expect(retry).not.toHaveBeenCalled()
  await fireEvent.click(button)
  expect(retry).toHaveBeenCalledOnce()
})
