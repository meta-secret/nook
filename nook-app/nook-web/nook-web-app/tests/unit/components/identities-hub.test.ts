import { WorkspaceLocation, WorkspaceRoute } from '$lib/app/workspace-route'
import { ExtensionSetupOfferKind } from '$lib/app/extension-setup'
import AuthenticatedVaultWorkspace from '$lib/components/app/AuthenticatedVaultWorkspace.svelte'
import { FirstRunStage, WorkspaceSection } from '$lib/vault/state/ui.svelte'
import { fireEvent, render } from '@testing-library/svelte'
import { flushSync, type ComponentProps } from 'svelte'
import { afterEach, describe, expect, test, vi } from 'vitest'
import { ok } from 'neverthrow'
import {
  IdentityDirectoryLoadKind,
  IdentityDirectorySelectionKind,
} from '$lib/components/devices-access/identity-directory-view'
import en from '../../../../../nook-platform/nook-app-common/locales/en.json' with { type: 'json' }
import ru from '../../../../../nook-platform/nook-app-common/locales/ru.json' with { type: 'json' }
import {
  assess_identity_health,
  NookBrowserExtensionInstallation,
  NookBrowserExtensionMembership,
  DeviceProtectionStatus,
  NookVaultManager,
  NookIdentityLocalAccessKind,
  NookIdentitySetupState,
  NookLocalVaultUnlockState,
} from '$app-wasm'
import {
  IdentityActionOutcome,
  IdentityControlViewKind,
  type IdentityControlView,
} from '$lib/vault/identity-control.svelte'
import { ProviderRowFixture } from '../provider-fixtures'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import IdentitiesHub from '../../../../nook-web-shared/src/vault-app/lib/components/identities/IdentitiesHub.svelte'

/** Longer than the directory loader's whole retry schedule. */
const RETRIES_SETTLED_MS = 10_000

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})

describe('identities hub', () => {
  test('reads the identity directory again when the identity log changes', async () => {
    const vault = VaultStateTestFixture.create()
    VaultStateTestFixture.runStorageImmediately(vault)
    const manager = new NookVaultManager()
    const reads = vi
      .spyOn(manager, 'identity_directory_snapshot_request')
      .mockImplementation(() => {
        throw new Error('directory read')
      })
    vi.spyOn(vault, 'admitManager').mockReturnValue(ok(manager))
    const props = {
      vault,
      onOpenVault: vi.fn(),
      onNewIdentity: vi.fn(),
      onRecoverIdentity: vi.fn(),
      onUseIdentity: vi.fn(),
    } satisfies ComponentProps<typeof IdentitiesHub>
    vi.useFakeTimers()

    render(IdentitiesHub, props)
    // Let the first read and its retries finish.
    await vi.advanceTimersByTimeAsync(RETRIES_SETTLED_MS)
    const settled = reads.mock.calls.length
    expect(settled).toBeGreaterThan(0)

    // A vault deleted everywhere from a card, or a device approved, is a new
    // projection of the identity log while the hub stays on screen.
    const reprojected: IdentityControlView = {
      kind: IdentityControlViewKind.Loading,
    }
    vault.identityControl.view = reprojected
    flushSync()
    await vi.advanceTimersByTimeAsync(RETRIES_SETTLED_MS)

    expect(reads.mock.calls.length).toBeGreaterThan(settled)
  })
})

function workspaceState() {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(en)
  const current = {
    identityId: 'idn_personal_01234567',
    setupState: NookIdentitySetupState.Established,
    pendingJoin: false,
    localAccess: NookIdentityLocalAccessKind.CurrentBrowser,
    words: ['lake', 'ice', 'star'],
    label: 'Personal',
    vaults: [],
    members: [],
  }
  const inactive = {
    ...current,
    identityId: 'idn_personal_98765432',
    words: ['hill', 'pine', 'rain'],
    setupState: NookIdentitySetupState.Established,
    pendingJoin: false,
    localAccess: NookIdentityLocalAccessKind.ThisBrowser,
  }
  const remote = {
    ...current,
    identityId: 'idn_remote',
    label: 'Remote',
    setupState: NookIdentitySetupState.Established,
    pendingJoin: false,
    localAccess: NookIdentityLocalAccessKind.OtherInstallation,
  }
  vault.identityDirectory = {
    kind: IdentityDirectoryLoadKind.Ready,
    view: {
      selection: {
        kind: IdentityDirectorySelectionKind.Selected,
        identityId: current.identityId,
      },
      identities: [inactive, remote, current],
    },
  }
  return { vault, current, inactive, remote }
}

function workspace() {
  const { vault, current, inactive, remote } = workspaceState()
  const props = {
    vault,
    onOpenVault: vi.fn(),
    onNewIdentity: vi.fn(),
    onRecoverIdentity: vi.fn(),
    onUseIdentity: vi.fn(),
  } satisfies ComponentProps<typeof IdentitiesHub>
  const view = render(IdentitiesHub, props)
  return { view, props, current, inactive, remote }
}

test('only the current keyring renders, with distinct choices for matching labels', async () => {
  const { view, props, current, inactive } = workspace()
  expect(view.getByTestId('identity-card').dataset.identityId).toBe(
    current.identityId,
  )
  const chooser = view.getByTestId('identity-switcher')
  await fireEvent.click(chooser)
  expect(chooser.textContent).toContain(en.workspace.switch_identity)
  const labels = view
    .getAllByTestId('identity-switch-option')
    .map((option) => option.textContent)
  expect(labels[0]).toContain('lake-ice-star')
  expect(labels[0]).toContain(en.workspace.status_locked)
  expect(labels[1]).not.toContain('98765432')
  expect(labels[1]).toContain('hill-pine-rain')
  expect(labels[1]).toContain(en.workspace.status_inactive)
  expect(labels[2]).toContain(en.workspace.status_elsewhere)
  await fireEvent.click(view.getByRole('button', { name: /hill-pine-rain/ }))
  expect(props.onUseIdentity).toHaveBeenCalledWith({
    identityId: inactive.identityId,
    storeId: '',
  })
  expect(props.onOpenVault).not.toHaveBeenCalled()
  expect(view.getByTestId('identity-card').dataset.identityId).toBe(
    current.identityId,
  )
  expect(chooser.getAttribute('aria-expanded')).toBe('false')
})

test('a locked keyring offers browser cleanup only after explicit confirmation', async () => {
  const { view, props } = workspace()
  props.vault.isInitializing = false
  const erase = vi
    .spyOn(props.vault, 'deleteLocalBrowserData')
    .mockResolvedValue()
  const cleanup = () => view.getByRole('button', { name: en.settings.cleanup })
  expect(props.vault.isAuthenticated).toBe(false)
  expect(view.queryByRole('button', { name: en.settings.cleanup })).toBeFalsy()
  await fireEvent.click(view.getByTestId('identity-switcher'))
  await fireEvent.click(view.getByTestId('keyring-more-options'))
  await fireEvent.click(cleanup())
  expect(view.getByText(en.settings.delete_local_confirm)).toBeTruthy()
  await fireEvent.click(view.getByRole('button', { name: en.common.cancel }))
  expect(document.activeElement).toBe(cleanup())
  expect(erase).not.toHaveBeenCalled()
  await fireEvent.click(cleanup())
  await fireEvent.click(
    view.getByRole('button', { name: en.settings.delete_local_confirm_button }),
  )
  expect(erase).toHaveBeenCalledOnce()
  expect(props.onUseIdentity).not.toHaveBeenCalled()
})

test('a remote preview does not switch the session and can be dismissed', async () => {
  const { view, props, current, remote } = workspace()
  const chooser = view.getByTestId('identity-switcher')
  await fireEvent.click(chooser)
  await fireEvent.click(view.getByRole('button', { name: /Remote/ }))
  expect(view.getByTestId('identity-card').dataset.identityId).toBe(
    remote.identityId,
  )
  expect(document.activeElement).toBe(view.getByTestId('identity-switcher'))
  await fireEvent.click(view.getByTestId('identity-switcher'))
  await fireEvent.click(
    view.getByRole('button', { name: /Personal.*lake-ice-star/ }),
  )
  expect(view.getByTestId('identity-card').dataset.identityId).toBe(
    current.identityId,
  )
  expect(props.onUseIdentity).not.toHaveBeenCalled()
  await fireEvent.click(view.getByTestId('identity-switcher'))
  await fireEvent.click(view.getByTestId('identity-new'))
  await fireEvent.click(view.getByTestId('identity-switcher'))
  await fireEvent.click(view.getByTestId('identity-recover'))
  expect(props.onNewIdentity).toHaveBeenCalledOnce()
  expect(props.onRecoverIdentity).toHaveBeenCalledOnce()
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
      identityHealth: assess_identity_health(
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
    await fireEvent.click(view.getByTestId('identity-protection-action'))
    expect(window.location.search).toBe('?step=cloud&from=keyring')
    expect(view.getByTestId('setup-cloud-overview')).toBeTruthy()

    // Returning to plain setup changes only the query and must restore the hub.
    expect(new WorkspaceLocation(WorkspaceRoute.Setup).navigate().isOk()).toBe(
      true,
    )
    flushSync()
    expect(view.queryByTestId('setup-workspace')).toBeFalsy()
    await fireEvent.click(view.getByTestId('identity-protection-action'))
    await fireEvent.click(view.getByTestId('setup-back-to-ready'))
    expect(window.location.pathname).toBe('/identities')
    expect(window.location.search).toBe('')
    expect(view.getByTestId('identity-protection')).toBeTruthy()
    expect(vault.activeVault).toEqual(original)
  })

  test('keeping a synced provider retains the device step only until leaving setup', async () => {
    const { vault, view } = setupWorkspace()
    await fireEvent.click(view.getByTestId('identity-protection-action'))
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
    vault.openSection(WorkspaceSection.Identities)
    flushSync()
    vault.openSection(WorkspaceSection.Setup)
    flushSync()
    expect(view.getByTestId('identities-hub')).toBeTruthy()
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
    currentHealth: assess_identity_health(
      copies,
      cloud,
      1,
      0,
      NookBrowserExtensionInstallation.NotOffered,
      NookBrowserExtensionMembership.NotJoined,
    ),
  })
  return { view, open, onManageSection, vault: props.vault }
}

test.each([0, 1])(
  'the current keyring opens its guide with %i non-cloud copies',
  async (copies) => {
    const setup = await protectionPicker({ copies, cloud: 0 })
    await fireEvent.click(setup.view.getByTestId('identity-protection-action'))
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
  setup.vault.identityPage = WorkspaceSection.Overview
  flushSync()
  await fireEvent.click(setup.view.getByTestId('identity-action-add-sync'))
  expect(setup.open).toHaveBeenCalledExactlyOnceWith({
    storeId: 'local',
    location: WorkspaceLocation.overviewCloudSetup,
  })
})

test('a completed copy adds another provider through management', async () => {
  const setup = await protectionPicker({ copies: 1, cloud: 1 })
  await fireEvent.click(
    setup.view.getByTestId('identity-protection-add-another'),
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
  await fireEvent.click(setup.view.getByTestId('identity-protection-action'))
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
  props.vault.identityDirectory = {
    kind: IdentityDirectoryLoadKind.Ready,
    view: {
      selection: { kind: IdentityDirectorySelectionKind.Empty },
      identities: [],
    },
  }
  flushSync()
  expect(view.queryByTestId('identity-switcher')).toBeFalsy()
  const actions = view.getByTestId('keyring-actions')
  expect(actions.classList.contains('max-w-[22rem]')).toBe(true)
  expect(actions.textContent).toContain(en.workspace.create_identity)
  expect(actions.textContent).toContain(en.workspace.join_identity)
  expect(
    Array.from(
      actions.querySelectorAll('button'),
      (button) => button.dataset.testid,
    ),
  ).toEqual(['identity-new', 'identity-recover', 'access-check-open-btn'])
  await fireEvent.click(view.getByTestId('identity-new'))
  await fireEvent.click(view.getByTestId('identity-recover'))
  expect(props.onNewIdentity).toHaveBeenCalledOnce()
  expect(props.onRecoverIdentity).toHaveBeenCalledOnce()
})

test('directory failure leaves local vault recovery available', async () => {
  const { view, props } = workspaceWithLocalVault()
  props.vault.identityDirectory = { kind: IdentityDirectoryLoadKind.Failed }
  flushSync()
  expect(view.queryByTestId('identity-switcher')).toBeFalsy()
  expect(view.getByRole('alert')).toBeTruthy()
  await fireEvent.click(view.getByTestId('identity-vault-row'))
  expect(props.onOpenVault).toHaveBeenCalledWith('local')
})

test('a pending additional join is available without replacing the current keyring', async () => {
  const { view, props, current, inactive } = workspace()
  props.vault.identityDirectory = {
    kind: IdentityDirectoryLoadKind.Ready,
    view: {
      selection: {
        kind: IdentityDirectorySelectionKind.Selected,
        identityId: current.identityId,
      },
      identities: [
        current,
        { ...inactive, setupState: NookIdentitySetupState.Provisional },
      ],
    },
  }
  flushSync()
  const trigger = view.getByTestId('identity-switcher')
  await fireEvent.click(trigger)
  expect(view.getAllByTestId('identity-switch-option')).toHaveLength(2)
  expect(view.getByTestId('identity-card').dataset.identityId).toBe(
    current.identityId,
  )
  await fireEvent.click(view.getByRole('button', { name: /Pending setup/ }))
  expect(props.onUseIdentity).toHaveBeenCalledWith({
    identityId: inactive.identityId,
    storeId: '',
  })
})

test('unlocking an adopted keyring restores its remote vaults without opening a vault or creating a log', async () => {
  const { view, props, current } = workspace()
  const { vault } = props
  const control = vault.identityControl
  const refresh = vi.spyOn(control, 'refresh')
  vi.spyOn(control, 'readAwayVaultNames').mockResolvedValue()
  const read = vi
    .spyOn(control, 'loadSnapshot')
    .mockImplementation(async () => {
      control.view = {
        kind: IdentityControlViewKind.Ready,
        snapshot: {
          identityId: current.identityId,
          identityLabel: current.label,
          standing: 'member',
          members: [],
          devices: [],
          deviceCount: 1,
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
      return ok(IdentityActionOutcome.Completed)
    })
  expect(view.queryByTestId('identity-vault-row')).toBeFalsy()
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  expect((await view.findByTestId('identity-vault-row')).dataset.storeId).toBe(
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
  vault.identityDirectory = {
    kind: IdentityDirectoryLoadKind.Ready,
    view: {
      selection: {
        kind: IdentityDirectorySelectionKind.Selected,
        identityId: current.identityId,
      },
      identities: [
        {
          ...current,
          setupState: NookIdentitySetupState.Provisional,
          pendingJoin: true,
        },
        inactive,
      ],
    },
  }
  flushSync()
  expect(view.getByTestId('identity-card-label').textContent).toContain(
    en.workspace.pending_join,
  )
  expect(view.queryByTestId('identity-new-vault')).toBeFalsy()
  await fireEvent.click(view.getByTestId('resume-keyring-setup'))
  expect(vault.workspaceSection).toBe(WorkspaceSection.Setup)
  expect(vault.firstRun).toBe(FirstRunStage.Discover)
})

test('only the first uncommitted key resumes guided setup after unlock', () => {
  const { view, props, current } = workspace()
  props.vault.identityDirectory = {
    kind: IdentityDirectoryLoadKind.Ready,
    view: {
      selection: {
        kind: IdentityDirectorySelectionKind.Selected,
        identityId: current.identityId,
      },
      identities: [
        { ...current, setupState: NookIdentitySetupState.Provisional },
      ],
    },
  }
  flushSync()
  expect(view.getByTestId('identity-card-label').textContent).toContain(
    en.workspace.pending_setup,
  )
  props.vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  flushSync()
  expect(view.queryByTestId('identity-card')).toBeFalsy()
})

test.each([en, ru])(
  'short switcher labels keep full accessible action names',
  async (locale) => {
    const { view, props } = workspace()
    props.vault.translations = JSON.stringify(locale)
    await fireEvent.click(view.getByTestId('identity-switcher'))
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
  props.vault.identityDirectory = {
    kind: IdentityDirectoryLoadKind.Ready,
    view: {
      selection: {
        kind: IdentityDirectorySelectionKind.Selected,
        identityId: current.identityId,
      },
      identities: [current],
    },
  }
  flushSync()
  const trigger = view.getByTestId('identity-switcher')
  await fireEvent.click(trigger)
  expect(view.queryByTestId('identity-switch-option')).toBeFalsy()
  const action = view.getByTestId('identity-new')
  action.focus()
  await fireEvent.keyDown(action, { key: 'Escape' })
  expect(document.activeElement).toBe(trigger)
  expect(trigger.getAttribute('aria-expanded')).toBe('false')
})

test('two identical names and fingerprints get distinct short IDs', async () => {
  const { view, props, current, inactive } = workspace()
  props.vault.identityDirectory = {
    kind: IdentityDirectoryLoadKind.Ready,
    view: {
      selection: {
        kind: IdentityDirectorySelectionKind.Selected,
        identityId: current.identityId,
      },
      identities: [current, { ...inactive, words: current.words }],
    },
  }
  flushSync()
  await fireEvent.click(view.getByTestId('identity-switcher'))
  const options = view.getAllByTestId('identity-switch-option')
  expect(options[0]?.textContent).toContain('#01234567')
  expect(options[1]?.textContent).toContain('#98765432')
})

test('a failed protection read offers a retry without attempting another passkey', async () => {
  const { view, props } = workspace()
  const init = vi.spyOn(props.vault, 'init').mockResolvedValue()
  props.vault.deviceProtectionStatus = DeviceProtectionStatus.Error
  flushSync()
  expect(view.queryByTestId('identity-unlock')).toBeFalsy()
  await fireEvent.click(view.getByTestId('identity-protection-retry'))
  expect(init).toHaveBeenCalledOnce()
  expect(props.onUseIdentity).not.toHaveBeenCalled()
})

test('an in-flight switch blocks actions on the previously displayed keyring', async () => {
  const { view, props } = workspace()
  await fireEvent.click(view.getByTestId('identity-switcher'))
  props.vault.identityTransitionPending = true
  flushSync()
  expect(view.getByTestId('identities-hub').getAttribute('aria-busy')).toBe(
    'true',
  )
  for (const action of [
    'identity-unlock',
    'identity-switcher',
    'access-check-open-btn',
    'identity-recover',
    'identity-new',
  ]) {
    expect(view.getByTestId(action)).toHaveProperty('disabled', true)
  }
})
