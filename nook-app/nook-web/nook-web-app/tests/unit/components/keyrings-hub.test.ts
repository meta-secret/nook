import { WorkspaceLocation, WorkspaceRoute } from '$lib/app/workspace-route'
import { ExtensionSetupOfferKind } from '$lib/app/extension-setup'
import AuthenticatedVaultWorkspace from '$lib/components/app/AuthenticatedVaultWorkspace.svelte'
import { FirstRunStage, WorkspaceSection } from '$lib/vault/state/ui.svelte'
import { fireEvent, render } from '@testing-library/svelte'
import { flushSync, type ComponentProps } from 'svelte'
import { afterEach, describe, expect, test, vi } from 'vitest'
import { ok } from 'neverthrow'
import {
  KeyringDirectoryLoadKind,
  KeyringDirectorySelectionKind,
} from '$lib/components/devices-access/keyring-directory-view'
import { en, ru } from '../../fixtures/locales'
import {
  assess_keyring_health,
  NookBrowserExtensionInstallation,
  NookBrowserExtensionMembership,
  DeviceProtectionStatus,
  NookVaultManager,
  NookKeyringLocalAccessKind,
  NookKeyringSetupState,
  NookLocalVaultUnlockState,
  KeyringKeyKind,
} from '$app-wasm'
import {
  KeyringActionOutcome,
  KeyringControlViewKind,
  type KeyringControlView,
} from '$lib/vault/keyring-control.svelte'
import { ProviderRowFixture } from '../provider-fixtures'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import KeyringsHub from '../../../../nook-web-shared/src/vault-app/lib/components/keyrings/KeyringsHub.svelte'

/** Longer than the directory loader's whole retry schedule. */
const RETRIES_SETTLED_MS = 10_000

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})

describe('keyrings hub', () => {
  test('reads the keyring directory again when the keyring log changes', async () => {
    const vault = VaultStateTestFixture.create()
    VaultStateTestFixture.runStorageImmediately(vault)
    const manager = new NookVaultManager()
    const reads = vi
      .spyOn(manager, 'keyring_directory_snapshot_request')
      .mockImplementation(() => {
        throw new Error('directory read')
      })
    vi.spyOn(vault, 'admitManager').mockReturnValue(ok(manager))
    const props = {
      vault,
      onOpenVault: vi.fn(),
      onNewKeyring: vi.fn(),
      onRecoverKeyring: vi.fn(),
      onUseKeyring: vi.fn(),
    } satisfies ComponentProps<typeof KeyringsHub>
    vi.useFakeTimers()

    render(KeyringsHub, props)
    // Let the first read and its retries finish.
    await vi.advanceTimersByTimeAsync(RETRIES_SETTLED_MS)
    const settled = reads.mock.calls.length
    expect(settled).toBeGreaterThan(0)

    // A vault deleted everywhere from a card, or a device approved, is a new
    // projection of the keyring log while the hub stays on screen.
    const reprojected: KeyringControlView = {
      kind: KeyringControlViewKind.Loading,
    }
    vault.keyringControl.view = reprojected
    flushSync()
    await vi.advanceTimersByTimeAsync(RETRIES_SETTLED_MS)

    expect(reads.mock.calls.length).toBeGreaterThan(settled)
  })
})

function workspaceState() {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(en)
  const current = {
    keyringId: 'idn_personal_01234567',
    setupState: NookKeyringSetupState.Established,
    pendingJoin: false,
    keyKind: KeyringKeyKind.NotOnThisBrowser,
    localAccess: NookKeyringLocalAccessKind.CurrentBrowser,
    words: ['lake', 'ice', 'star'],
    label: 'Personal',
    vaults: [],
    members: [],
  }
  const inactive = {
    ...current,
    keyringId: 'idn_personal_98765432',
    words: ['hill', 'pine', 'rain'],
    setupState: NookKeyringSetupState.Established,
    pendingJoin: false,
    localAccess: NookKeyringLocalAccessKind.ThisBrowser,
  }
  const remote = {
    ...current,
    keyringId: 'idn_remote',
    label: 'Remote',
    setupState: NookKeyringSetupState.Established,
    pendingJoin: false,
    localAccess: NookKeyringLocalAccessKind.OtherInstallation,
  }
  vault.keyringDirectory = {
    kind: KeyringDirectoryLoadKind.Ready,
    view: {
      selection: {
        kind: KeyringDirectorySelectionKind.Selected,
        keyringId: current.keyringId,
      },
      keyrings: [inactive, remote, current],
    },
  }
  return { vault, current, inactive, remote }
}

function workspace() {
  const { vault, current, inactive, remote } = workspaceState()
  const props = {
    vault,
    onOpenVault: vi.fn(),
    onNewKeyring: vi.fn(),
    onRecoverKeyring: vi.fn(),
    onUseKeyring: vi.fn(),
  } satisfies ComponentProps<typeof KeyringsHub>
  const view = render(KeyringsHub, props)
  return { view, props, current, inactive, remote }
}

test('only the current keyring renders, with distinct choices for matching labels', async () => {
  const { view, props, current, inactive } = workspace()
  expect(view.getByTestId('keyring-card').dataset.keyringId).toBe(
    current.keyringId,
  )
  const chooser = view.getByTestId('keyring-switcher')
  await fireEvent.click(chooser)
  expect(chooser.textContent).toContain(en.workspace.switch_identity)
  const labels = view
    .getAllByTestId('keyring-switch-option')
    .map((option) => option.textContent)
  expect(labels[0]).toContain('lake-ice-star')
  expect(labels[0]).toContain(en.workspace.status_locked)
  expect(labels[1]).not.toContain('98765432')
  expect(labels[1]).toContain('hill-pine-rain')
  expect(labels[1]).toContain(en.workspace.status_inactive)
  expect(labels[2]).toContain(en.workspace.status_elsewhere)
  await fireEvent.click(view.getByRole('button', { name: /hill-pine-rain/ }))
  expect(props.onUseKeyring).toHaveBeenCalledWith({
    keyringId: inactive.keyringId,
    storeId: '',
  })
  expect(props.onOpenVault).not.toHaveBeenCalled()
  expect(view.getByTestId('keyring-card').dataset.keyringId).toBe(
    current.keyringId,
  )
  expect(chooser.getAttribute('aria-expanded')).toBe('false')
})

test('a locked keyring requires confirmation before clearing this browser', async () => {
  const { view, props } = workspace()
  props.vault.isInitializing = false
  const erase = vi
    .spyOn(props.vault, 'deleteLocalBrowserData')
    .mockResolvedValue()
  const name = en.settings.delete_local_button
  expect(props.vault.isAuthenticated).toBe(false)
  expect(view.queryByRole('button', { name })).toBeFalsy()
  await fireEvent.click(view.getByTestId('keyring-switcher'))
  expect(view.queryByTestId('keyring-more-options')).toBeFalsy()
  expect(erase).not.toHaveBeenCalled()
  await fireEvent.click(view.getByRole('button', { name }))
  expect(erase).not.toHaveBeenCalled()
  const cancel = view.getByTestId('delete-local-vault-cancel')
  expect(document.activeElement).toBe(cancel)
  await fireEvent.click(cancel)
  expect(document.activeElement).toBe(view.getByRole('button', { name }))
  expect(erase).not.toHaveBeenCalled()
  await fireEvent.click(view.getByRole('button', { name }))
  await fireEvent.click(view.getByTestId('delete-local-vault-confirm'))
  expect(erase).toHaveBeenCalledOnce()
  expect(props.onUseKeyring).not.toHaveBeenCalled()
})

test('a remote preview does not switch the session and can be dismissed', async () => {
  const { view, props, current, remote } = workspace()
  const chooser = view.getByTestId('keyring-switcher')
  await fireEvent.click(chooser)
  await fireEvent.click(view.getByRole('button', { name: /Remote/ }))
  expect(view.getByTestId('keyring-card').dataset.keyringId).toBe(
    remote.keyringId,
  )
  expect(document.activeElement).toBe(view.getByTestId('keyring-switcher'))
  await fireEvent.click(view.getByTestId('keyring-switcher'))
  await fireEvent.click(
    view.getByRole('button', { name: /Personal.*lake-ice-star/ }),
  )
  expect(view.getByTestId('keyring-card').dataset.keyringId).toBe(
    current.keyringId,
  )
  expect(props.onUseKeyring).not.toHaveBeenCalled()
  await fireEvent.click(view.getByTestId('keyring-switcher'))
  await fireEvent.click(view.getByTestId('keyring-new'))
  await fireEvent.click(view.getByTestId('keyring-switcher'))
  await fireEvent.click(view.getByTestId('keyring-recover'))
  expect(props.onNewKeyring).toHaveBeenCalledOnce()
  expect(props.onRecoverKeyring).toHaveBeenCalledOnce()
})

function localEntry(storeId: string) {
  return {
    storeId,
    label: 'Local vault',
    lastUnlockedAt: '',
    unlockState: NookLocalVaultUnlockState.Unlocked,
    display_label: () => 'Local vault',
    free: vi.fn(),
    [Symbol.dispose]: vi.fn(),
  }
}

function workspaceWithLocalVault() {
  const { view, props } = workspace()
  props.vault.localVaults = [localEntry('local')]
  return { view, props }
}

describe('cloud setup with two local vaults', () => {
  const initialUrl = window.location.href

  afterEach(() => {
    window.history.replaceState({}, '', initialUrl)
  })

  function setupWorkspace() {
    window.history.replaceState({}, '', '/setup')
    const { vault } = workspaceState()
    vault.workspaceSection = WorkspaceSection.Setup
    vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    vault.isInitializing = false
    vault.isAuthenticated = true
    vault.openActiveVault('local')
    vault.localVaults = [localEntry('local'), localEntry('other')]
    vault.providersLoaded = true
    const props = {
      vault,
      keyringHealth: assess_keyring_health(
        0,
        0,
        1,
        0,
        NookBrowserExtensionInstallation.NotOffered,
        NookBrowserExtensionMembership.NotJoined,
      ),
      extensionSetupState: { kind: ExtensionSetupOfferKind.Hidden },
      onExtensionOpenPanel: vi.fn(),
      onSettingsReconnect: vi.fn(),
      onEditorOpenChange: vi.fn(),
    } satisfies ComponentProps<typeof AuthenticatedVaultWorkspace>
    const view = render(AuthenticatedVaultWorkspace, props)
    return { vault, view }
  }

  test('the active vault opens its cloud picker from plain setup and Back restores the hub', async () => {
    const { vault, view } = setupWorkspace()
    const original = vault.activeVault
    expect(view.queryByTestId('setup-workspace')).toBeFalsy()
    await fireEvent.click(view.getByTestId('keyring-protection-toggle'))
    await fireEvent.click(view.getByTestId('keyring-protection-action'))
    expect(window.location.search).toBe('?step=cloud&from=keyring')
    expect(view.getByTestId('setup-cloud-overview')).toBeTruthy()

    // Returning to plain setup changes only the query and must restore the hub.
    expect(new WorkspaceLocation(WorkspaceRoute.Setup).navigate().isOk()).toBe(
      true,
    )
    flushSync()
    expect(view.queryByTestId('setup-workspace')).toBeFalsy()
    await fireEvent.click(view.getByTestId('keyring-protection-toggle'))
    await fireEvent.click(view.getByTestId('keyring-protection-action'))
    await fireEvent.click(view.getByTestId('setup-back-to-ready'))
    expect(window.location.pathname).toBe('/identities')
    expect(window.location.search).toBe('')
    // The hub comes back with its checklist as the card's closed row.
    expect(
      view
        .getByTestId('keyring-protection-toggle')
        .getAttribute('aria-expanded'),
    ).toBe('false')
    expect(vault.activeVault).toEqual(original)
  })

  test('keeping a synced provider retains the device step only until leaving setup', async () => {
    const { vault, view } = setupWorkspace()
    await fireEvent.click(view.getByTestId('keyring-protection-toggle'))
    await fireEvent.click(view.getByTestId('keyring-protection-action'))
    const provider = ProviderRowFixture.s3(
      ProviderRowFixture.unscoped('bucket'),
    )
    vault.providers = [
      {
        ...provider,
        syncCheckpoint: {
          state: 'synced',
          version: { state: 'unknown' },
          synced_at: '2026-01-01T00:00:00Z',
          revision: { state: 'unknown' },
          common_content_hash: 'fixture',
        },
      },
    ]
    flushSync()
    await fireEvent.click(view.getByTestId('provider-option-s3'))
    expect(window.location.search).toBe('')
    expect(view.getByTestId('add-device-page')).toBeTruthy()
    vault.openSection(WorkspaceSection.Keyrings)
    flushSync()
    vault.openSection(WorkspaceSection.Setup)
    flushSync()
    expect(view.getByTestId('keyrings-hub')).toBeTruthy()
    expect(view.queryByTestId('setup-workspace')).toBeFalsy()
  })
})

async function protectionPicker({
  copies,
  cloud,
}: {
  copies: number
  cloud: number
}) {
  const { view, props } = workspaceWithLocalVault()
  props.vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  const open = vi.fn()
  const onManageSection = vi.fn()
  await view.rerender({
    ...props,
    onManageSection,
    onSetupCloud: open,
    currentHealth: assess_keyring_health(
      copies,
      cloud,
      1,
      0,
      NookBrowserExtensionInstallation.NotOffered,
      NookBrowserExtensionMembership.NotJoined,
    ),
  })
  // The checklist opens only from its row on the card.
  await fireEvent.click(view.getByTestId('keyring-protection-toggle'))
  return { view, open, onManageSection, vault: props.vault }
}

test.each([0, 1])(
  'the current keyring opens its guide with %i non-cloud copies',
  async (copies) => {
    const setup = await protectionPicker({ copies, cloud: 0 })
    await fireEvent.click(setup.view.getByTestId('keyring-protection-action'))
    expect(setup.open).toHaveBeenCalledExactlyOnceWith({
      storeId: 'local',
      location: WorkspaceLocation.keyringCloudSetup,
    })
    expect(setup.onManageSection).not.toHaveBeenCalled()
  },
)

test('the unlocked overview opens setup with the same unambiguous local vault', async () => {
  const setup = await protectionPicker({ copies: 0, cloud: 0 })
  setup.vault.providersLoaded = true
  setup.vault.keyringPage = WorkspaceSection.Overview
  flushSync()
  await fireEvent.click(setup.view.getByTestId('keyring-action-add-sync'))
  expect(setup.open).toHaveBeenCalledExactlyOnceWith({
    storeId: 'local',
    location: WorkspaceLocation.overviewCloudSetup,
  })
})

test('a completed copy adds another provider through management', async () => {
  const setup = await protectionPicker({ copies: 1, cloud: 1 })
  await fireEvent.click(
    setup.view.getByTestId('keyring-protection-add-another'),
  )
  expect(setup.open).not.toHaveBeenCalled()
  expect(setup.onManageSection).toHaveBeenCalledWith(
    expect.objectContaining({ section: WorkspaceSection.Sync }),
  )
})

test('the checklist does not choose between two available vaults', async () => {
  const setup = await protectionPicker({ copies: 0, cloud: 0 })
  setup.vault.localVaults = [localEntry('local'), localEntry('other')]
  flushSync()
  await fireEvent.click(setup.view.getByTestId('keyring-protection-action'))
  expect(setup.open).not.toHaveBeenCalled()
  expect(setup.onManageSection).toHaveBeenCalledWith(
    expect.objectContaining({
      storeId: 'local',
      section: WorkspaceSection.Sync,
    }),
  )
})

test('a local vault without a keyring retains compact create, join and check actions', async () => {
  const { view, props } = workspaceWithLocalVault()
  props.vault.keyringDirectory = {
    kind: KeyringDirectoryLoadKind.Ready,
    view: {
      selection: { kind: KeyringDirectorySelectionKind.Empty },
      keyrings: [],
    },
  }
  flushSync()
  expect(view.queryByTestId('keyring-switcher')).toBeFalsy()
  const actions = view.getByTestId('keyring-actions')
  expect(actions.classList.contains('max-w-[22rem]')).toBe(true)
  expect(actions.textContent).toContain(en.workspace.create_identity)
  expect(actions.textContent).toContain(en.workspace.join_identity)
  expect(
    Array.from(
      actions.querySelectorAll('button'),
      (button) => button.dataset.testid,
    ),
  ).toEqual(['keyring-new', 'keyring-recover', 'access-check-open-btn'])
  await fireEvent.click(view.getByTestId('keyring-new'))
  await fireEvent.click(view.getByTestId('keyring-recover'))
  expect(props.onNewKeyring).toHaveBeenCalledOnce()
  expect(props.onRecoverKeyring).toHaveBeenCalledOnce()
})

test('directory failure leaves local vault recovery available', async () => {
  const { view, props } = workspaceWithLocalVault()
  props.vault.keyringDirectory = { kind: KeyringDirectoryLoadKind.Failed }
  flushSync()
  expect(view.queryByTestId('keyring-switcher')).toBeFalsy()
  expect(view.getByRole('alert')).toBeTruthy()
  await fireEvent.click(view.getByTestId('keyring-vault-row'))
  expect(props.onOpenVault).toHaveBeenCalledWith('local')
})

test('a pending additional join is available without replacing the current keyring', async () => {
  const { view, props, current, inactive } = workspace()
  props.vault.keyringDirectory = {
    kind: KeyringDirectoryLoadKind.Ready,
    view: {
      selection: {
        kind: KeyringDirectorySelectionKind.Selected,
        keyringId: current.keyringId,
      },
      keyrings: [
        current,
        { ...inactive, setupState: NookKeyringSetupState.Provisional },
      ],
    },
  }
  flushSync()
  const trigger = view.getByTestId('keyring-switcher')
  await fireEvent.click(trigger)
  expect(view.getAllByTestId('keyring-switch-option')).toHaveLength(2)
  expect(view.getByTestId('keyring-card').dataset.keyringId).toBe(
    current.keyringId,
  )
  await fireEvent.click(view.getByRole('button', { name: /Pending setup/ }))
  expect(props.onUseKeyring).toHaveBeenCalledWith({
    keyringId: inactive.keyringId,
    storeId: '',
  })
})

test('unlocking an adopted keyring restores its remote vaults without opening a vault or creating a log', async () => {
  const { view, props, current } = workspace()
  const { vault } = props
  const control = vault.keyringControl
  const refresh = vi.spyOn(control, 'refresh')
  vi.spyOn(control, 'readAwayVaultNames').mockResolvedValue()
  const read = vi
    .spyOn(control, 'loadSnapshot')
    .mockImplementation(async () => {
      control.view = {
        kind: KeyringControlViewKind.Ready,
        snapshot: {
          keyringId: current.keyringId,
          keyringLabel: current.label,
          standing: 'member',
          members: [],
          devices: [],
          deviceCount: 1,
          creation: { state: 'Unavailable' },
          extensionOnThisDevice: 'notJoined',
          joinRequests: [],
          vaults: [
            {
              storeId: 'store_remote',
              grantedToCurrentInstallation: true,
              membersMissingDek: [],
            },
          ],
          mounts: [],
          recoveryPassphrases: [],
        },
      }
      return ok(KeyringActionOutcome.Completed)
    })
  expect(view.queryByTestId('keyring-vault-row')).toBeFalsy()
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  expect((await view.findByTestId('keyring-vault-row')).dataset.storeId).toBe(
    'store_remote',
  )
  expect(read).toHaveBeenCalledOnce()
  expect(refresh).not.toHaveBeenCalled()
  expect(vault.isAuthenticated).toBe(false)
  expect(props.onOpenVault).not.toHaveBeenCalled()
})

test('an unlocked applicant can return to cloud discovery without consuming its key', async () => {
  const { view, props, current, inactive } = workspace()
  const vault = props.vault
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  vault.keyringDirectory = {
    kind: KeyringDirectoryLoadKind.Ready,
    view: {
      selection: {
        kind: KeyringDirectorySelectionKind.Selected,
        keyringId: current.keyringId,
      },
      keyrings: [
        {
          ...current,
          setupState: NookKeyringSetupState.Provisional,
          pendingJoin: true,
        },
        inactive,
      ],
    },
  }
  flushSync()
  expect(view.getByTestId('keyring-card-label').textContent).toContain(
    en.workspace.pending_join,
  )
  expect(view.queryByTestId('keyring-new-vault')).toBeFalsy()
  await fireEvent.click(view.getByTestId('resume-keyring-setup'))
  expect(vault.workspaceSection).toBe(WorkspaceSection.Setup)
  expect(vault.firstRun).toBe(FirstRunStage.Discover)
})

test('only the first uncommitted key resumes guided setup after unlock', () => {
  const { view, props, current } = workspace()
  props.vault.keyringDirectory = {
    kind: KeyringDirectoryLoadKind.Ready,
    view: {
      selection: {
        kind: KeyringDirectorySelectionKind.Selected,
        keyringId: current.keyringId,
      },
      keyrings: [{ ...current, setupState: NookKeyringSetupState.Provisional }],
    },
  }
  flushSync()
  expect(view.getByTestId('keyring-card-label').textContent).toContain(
    en.workspace.pending_setup,
  )
  props.vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  flushSync()
  expect(view.queryByTestId('keyring-card')).toBeFalsy()
})

test.each([en, ru])(
  'short switcher labels keep full accessible action names',
  async (locale) => {
    const { view, props } = workspace()
    props.vault.translations = JSON.stringify(locale)
    await fireEvent.click(view.getByTestId('keyring-switcher'))
    const { workspace: labels, access_check: access } = locale
    const actions = view.getByTestId('keyring-actions')
    expect(Array.from(actions.querySelectorAll('button'))).toEqual([
      view.getByRole('button', { name: labels.create_identity }),
      view.getByRole('button', { name: labels.join_identity }),
      view.getByRole('button', { name: access.open }),
    ])
    expect(
      Array.from(actions.querySelectorAll('button'), (button) =>
        button.textContent?.trim(),
      ),
    ).toEqual([labels.switch_create, labels.switch_join, labels.switch_check])
  },
)

test('a single keyring retains create and join actions with Escape focus return', async () => {
  const { view, props, current } = workspace()
  props.vault.keyringDirectory = {
    kind: KeyringDirectoryLoadKind.Ready,
    view: {
      selection: {
        kind: KeyringDirectorySelectionKind.Selected,
        keyringId: current.keyringId,
      },
      keyrings: [current],
    },
  }
  flushSync()
  const trigger = view.getByTestId('keyring-switcher')
  await fireEvent.click(trigger)
  expect(view.queryByTestId('keyring-switch-option')).toBeFalsy()
  const action = view.getByTestId('keyring-new')
  action.focus()
  await fireEvent.keyDown(action, { key: 'Escape' })
  expect(document.activeElement).toBe(trigger)
  expect(trigger.getAttribute('aria-expanded')).toBe('false')
})

test('two identical names and fingerprints get distinct short IDs', async () => {
  const { view, props, current, inactive } = workspace()
  props.vault.keyringDirectory = {
    kind: KeyringDirectoryLoadKind.Ready,
    view: {
      selection: {
        kind: KeyringDirectorySelectionKind.Selected,
        keyringId: current.keyringId,
      },
      keyrings: [current, { ...inactive, words: current.words }],
    },
  }
  flushSync()
  await fireEvent.click(view.getByTestId('keyring-switcher'))
  const options = view.getAllByTestId('keyring-switch-option')
  expect(options[0]?.textContent).toContain('#01234567')
  expect(options[1]?.textContent).toContain('#98765432')
})

test('a failed protection read offers a retry without attempting another passkey', async () => {
  const { view, props } = workspace()
  const init = vi.spyOn(props.vault, 'init').mockResolvedValue()
  props.vault.deviceProtectionStatus = DeviceProtectionStatus.Error
  flushSync()
  expect(view.queryByTestId('keyring-unlock')).toBeFalsy()
  await fireEvent.click(view.getByTestId('keyring-protection-retry'))
  expect(init).toHaveBeenCalledOnce()
  expect(props.onUseKeyring).not.toHaveBeenCalled()
})

test('an in-flight switch blocks actions on the previously displayed keyring', async () => {
  const { view, props } = workspace()
  await fireEvent.click(view.getByTestId('keyring-switcher'))
  props.vault.keyringTransitionPending = true
  flushSync()
  expect(view.getByTestId('keyrings-hub').getAttribute('aria-busy')).toBe(
    'true',
  )
  for (const action of [
    'keyring-unlock',
    'keyring-switcher',
    'access-check-open-btn',
    'keyring-recover',
    'keyring-new',
  ]) {
    expect(view.getByTestId(action)).toHaveProperty('disabled', true)
  }
})
