import { KeyringDetailsFixture } from '../keyring-details-fixture'
import { fireEvent, render, within } from '@testing-library/svelte'
import { tick, type ComponentProps } from 'svelte'
import { afterEach, beforeAll, describe, expect, test, vi } from 'vitest'
import initNookWasm, {
  assess_identity_health,
  NookBrowserExtensionInstallation,
  NookBrowserExtensionMembership,
  NookVaultManager,
} from '$app-wasm'
import { type StorageProvider } from '$lib/auth/providers'
import { ProviderRowFixture } from '../provider-fixtures'
import { ok, type Result } from 'neverthrow'
import {
  IdentityActionOutcome,
  IdentityControlViewKind,
  type IdentityControlView,
  type KeyringRename,
} from '$lib/vault/identity-control.svelte'
import type { IdentityControlSnapshot, IdentityMemberView } from '$app-wasm'
import type { VaultState } from '$lib/vault.svelte'
import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import IdentityPanel from '../../../../nook-web-shared/src/vault-app/lib/components/identity-control/IdentityPanel.svelte'
import IdentityOverviewPanel from '../../../../nook-web-shared/src/vault-app/lib/components/identity-control/IdentityOverviewPanel.svelte'
import { IdentityDirectoryLoader } from '$lib/components/identities/identity-directory-loader.svelte'
import { SerialOperationQueue } from '$lib/runtime/serial-operation-queue'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'

beforeAll(async () => {
  await initNookWasm()
})

afterEach(() => vi.restoreAllMocks())

function cloudProvider(): StorageProvider {
  return {
    ...ProviderRowFixture.github(ProviderRowFixture.unscoped('github-1')),
    label: 'GitHub',
  }
}

type PanelOptions = {
  prepare?: (vault: VaultState) => void
  onSetupCloud?: () => void
}

function renderPanel(
  providers: StorageProvider[],
  { prepare, onSetupCloud }: PanelOptions = {},
) {
  const vault = VaultStateTestFixture.create()
  vault.providers = providers
  vault.providersLoaded = true
  prepare?.(vault)
  vi.spyOn(vault.identityControl, 'followOpenVault').mockResolvedValue(
    ok(IdentityActionOutcome.Completed),
  )
  const onOpen = vi.fn()
  const onAddSyncProvider = vi.fn()
  const props = {
    vault,
    health: assess_identity_health(
      0,
      providers.length,
      1,
      3,
      NookBrowserExtensionInstallation.NotOffered,
      NookBrowserExtensionMembership.NotJoined,
    ),
    onOpen,
    onAddSyncProvider,
    ...(onSetupCloud ? { onSetupCloud } : {}),
  } satisfies ComponentProps<typeof IdentityPanel>
  return { view: render(IdentityPanel, props), onOpen, onAddSyncProvider }
}

describe('identity panel', () => {
  test('orders devices and sync, then management, then details', () => {
    const { view } = renderPanel([cloudProvider()])

    const sync = view.getByTestId('identity-panel-sync')
    const manage = view.getByTestId('identity-panel-manage')
    const details = view.getByTestId('identity-panel-details')
    const follows = (first: Element, second: Element) =>
      Boolean(
        first.compareDocumentPosition(second) &
        Node.DOCUMENT_POSITION_FOLLOWING,
      )
    expect(follows(sync, manage)).toBe(true)
    expect(follows(manage, details)).toBe(true)
    const inside = (panel: Element, testId: string) =>
      Boolean(panel.querySelector(`[data-testid="${testId}"]`))
    // Sync providers come first: a device joins through one.
    const providers = view.getByTestId('identity-panel-providers')
    const devices = view.getByTestId('identity-panel-devices')
    expect(follows(providers, devices)).toBe(true)
    expect(inside(providers, 'identity-panel-provider-github')).toBe(true)
    expect(inside(providers, 'identity-action-add-sync')).toBe(true)
    expect(inside(devices, 'identity-action-add-device')).toBe(true)
    expect(inside(manage, 'overview-open-vaults')).toBe(true)
    expect(inside(manage, 'overview-browser-settings')).toBe(true)
    expect(inside(sync, 'overview-open-devices')).toBe(true)
    expect(inside(sync, 'identity-panel-device')).toBe(true)
    expect(inside(details, 'overview-keys')).toBe(true)
  })

  test('without a cloud provider, adding one leads and adding a device waits', async () => {
    const { view, onAddSyncProvider } = renderPanel([])

    expect(
      view.getByTestId('identity-action-add-device').hasAttribute('disabled'),
    ).toBe(true)
    expect(view.getByTestId('identity-panel-providers').dataset.state).toBe(
      'risk',
    )
    expect(view.queryAllByTestId('overview-open-sync')).toHaveLength(0)
    // Adding a provider is the one lead action: everything else waits on it.
    const leads = view.container.querySelectorAll('[data-lead="true"]')
    expect([...leads].map((lead) => lead.getAttribute('data-testid'))).toEqual([
      'identity-action-add-sync',
    ])
    await fireEvent.click(view.getByTestId('identity-action-add-sync'))

    expect(onAddSyncProvider).toHaveBeenCalledOnce()
  })

  test('the cloud lead opens setup while Manage retains access to every provider', async () => {
    const setup = vi.fn()
    const options: PanelOptions = { onSetupCloud: setup }
    const { view, onOpen, onAddSyncProvider } = renderPanel([], options)
    await fireEvent.click(view.getByTestId('identity-action-add-sync'))
    expect(setup).toHaveBeenCalledOnce()
    expect(onAddSyncProvider).not.toHaveBeenCalled()
    await fireEvent.click(view.getByTestId('overview-open-sync'))
    expect(onOpen).toHaveBeenCalledExactlyOnceWith(WorkspaceSection.Sync)
  })

  test('an existing cloud copy keeps adding providers in management', async () => {
    const setup = vi.fn()
    const options: PanelOptions = { onSetupCloud: setup }
    const { view, onAddSyncProvider } = renderPanel([cloudProvider()], options)
    await fireEvent.click(view.getByTestId('identity-action-add-sync'))
    expect(setup).not.toHaveBeenCalled()
    expect(onAddSyncProvider).toHaveBeenCalledOnce()
  })

  test('shows verified creation details until the active keyring is locked', async () => {
    const unlocked = KeyringDetailsFixture.unlocked()
    const vault = VaultStateTestFixture.create()
    vault.identityControl.view = {
      kind: IdentityControlViewKind.Ready,
      snapshot: {
        identityId: 'idn_travel',
        identityLabel: 'Travel',
        standing: 'member',
        members: [],
        devices: [],
        deviceCount: 1,
        creation: {
          state: 'Verified',
          created_at: { state: 'reported', at: Date.UTC(2024, 0, 2) },
          site: { state: 'Recorded', origin: 'https://nokey.sh' },
          creator: unlocked.creator,
          creator_device: { state: 'Unreadable' },
          registrations: unlocked.registrations,
        },
        extensionOnThisDevice: 'notJoined',
        joinRequests: [],
        vaults: [],
        mounts: [],
        recoveryPassphrases: [],
      },
    }
    vi.spyOn(vault.identityControl, 'followOpenVault').mockResolvedValue(
      ok(IdentityActionOutcome.Completed),
    )
    const rename = vi
      .spyOn(vault.identityControl, 'renameKeyring')
      .mockResolvedValue(ok(IdentityActionOutcome.Completed))
    const view = render(IdentityOverviewPanel, {
      vault,
      health: assess_identity_health(
        0,
        1,
        1,
        0,
        NookBrowserExtensionInstallation.NotOffered,
        NookBrowserExtensionMembership.NotJoined,
      ),
      onOpen: vi.fn(),
      onAddSyncProvider: vi.fn(),
      onClose: vi.fn(),
    })

    const details = view.getByTestId('identity-panel-details')
    expect(details.textContent).toContain('https://nokey.sh')
    expect(details.textContent).toContain('Office laptop')
    expect(details.textContent).toContain(
      vault.t(I18N_KEYS.ProviderVaultsDeviceUnreadable),
    )
    expect(details.textContent).not.toContain(unlocked.creator.app_id)
    // The keyring's name is the title; renaming is the edit icon beside it.
    expect(view.getByTestId('identity-overview-title').textContent).toContain(
      'Travel',
    )
    expect(
      view.getByTestId('identity-overview-rename').getAttribute('aria-label'),
    ).toBe(vault.t(I18N_KEYS.IdentityControlRenameKeyring))
    await fireEvent.click(view.getByTestId('identity-overview-rename'))
    const input = view.getByLabelText(vault.t(I18N_KEYS.NewIdentityNameLabel))
    expect(input).toHaveProperty('value', 'Travel')
    expect(view.getByText(vault.t(I18N_KEYS.FirstRunNameBody)).id).toBe(
      input.getAttribute('aria-describedby'),
    )
    await fireEvent.input(input, { target: { value: 'Shared travel' } })
    const form = view.getByTestId('identity-rename-save').closest('form')
    if (!form) throw new Error('Rename requires a form')
    await fireEvent.submit(form)

    expect(rename).toHaveBeenCalledExactlyOnceWith({
      identityId: 'idn_travel',
      label: 'Shared travel',
    })
    expect(view.queryAllByTestId('identity-rename-input')).toHaveLength(0)
    vault.clearUnlockedSession(false)
    await tick()
    expect(view.queryByTestId('keyring-origin')).toBeFalsy()
    expect(view.container.textContent).not.toContain('Office laptop')
  })

  test('reports an interrupted rename without syncing the newly selected keyring', async () => {
    const vault = VaultStateTestFixture.create()
    const manager = new NookVaultManager()
    const queue = new SerialOperationQueue()
    vault.enqueueStorage = <Value, Failure>(
      operation: () => Result<Value, Failure> | Promise<Result<Value, Failure>>,
    ) => queue.enqueue(operation)
    const originalId = 'idn_travel'
    const nextId = 'idn_home'
    let selectedId = originalId
    vi.spyOn(vault, 'admitManager').mockReturnValue(ok(manager))
    vi.spyOn(IdentityDirectoryLoader.prototype, 'reload').mockResolvedValue()
    const snapshot: IdentityControlSnapshot = {
      identityId: originalId,
      identityLabel: 'Travel',
      standing: 'member',
      members: [],
      devices: [],
      deviceCount: 1,
      creation: { state: 'Unavailable' },
      extensionOnThisDevice: 'notJoined',
      joinRequests: [],
      vaults: [],
      mounts: [],
      recoveryPassphrases: [],
    }
    vi.spyOn(manager, 'identity_control_snapshot').mockImplementation(
      async () => ({
        ...snapshot,
        identityId: selectedId,
      }),
    )
    const appendedOn: string[] = []
    const append = vi
      .spyOn(manager, 'rename_identity')
      .mockImplementation(async () => {
        appendedOn.push(selectedId)
      })
    const record = vi.spyOn(manager, 'record_identity_provider_mounts')
    const replicate = vi.spyOn(manager, 'sync_identity_log_with_provider')
    const request: KeyringRename = {
      identityId: originalId,
      label: 'Shared travel',
    }
    const rename = vault.identityControl.renameKeyring(request)
    const select = await vault.enqueueStorage(() => {
      selectedId = nextId
      return ok(nextId)
    })
    expect(select.isOk()).toBe(true)
    expect((await rename).isErr()).toBe(true)
    expect(append).toHaveBeenCalledExactlyOnceWith(request.label)
    expect(appendedOn).toEqual([originalId])
    expect(record).not.toHaveBeenCalled()
    expect(replicate).not.toHaveBeenCalled()
    expect(selectedId).toBe(nextId)
  })

  test('each action and detail opens its page', async () => {
    const { view, onOpen } = renderPanel([cloudProvider()])

    await fireEvent.click(view.getByTestId('identity-action-add-device'))
    await fireEvent.click(view.getByTestId('overview-open-sync'))
    await fireEvent.click(view.getByTestId('overview-open-devices'))
    await fireEvent.click(view.getByTestId('overview-keys'))

    expect(onOpen.mock.calls).toEqual([
      [WorkspaceSection.AddDevice],
      [WorkspaceSection.Sync],
      [WorkspaceSection.Devices],
      [WorkspaceSection.Keys],
    ])
  })

  test('a provider no vault has synced through yet reads as connected', () => {
    const { view } = renderPanel([cloudProvider()])

    const row = view.getByTestId('identity-panel-provider-github')
    expect(row.textContent).toContain('Connected')
    expect(row.textContent).not.toContain('Not synced yet')
    // The rows open their pages: no separate Manage button beside them.
    expect(view.queryAllByRole('button', { name: 'Manage' })).toHaveLength(0)
  })
})

describe('identity panel devices', () => {
  function app(
    appId: string,
    label: string,
    current: boolean,
  ): IdentityMemberView {
    return {
      appId,
      label,
      isCurrentInstallation: current && label === 'Chrome on Mac',
      onCurrentDevice: current,
      approvedBy: { kind: 'founder' },
    }
  }

  test('groups the apps on one device into one row with their keys', () => {
    function prepare(vault: VaultState) {
      const here = [
        app('app_web', 'Chrome on Mac', true),
        app('app_ext', 'Nook Extension', true),
      ]
      const other = [app('app_phone', 'Phone', false)]
      const snapshot: IdentityControlSnapshot = {
        identityId: 'idn_test',
        identityLabel: 'Personal',
        standing: 'member',
        members: [...here, ...other],
        devices: [
          { apps: here, current: true },
          { apps: other, current: false },
        ],
        deviceCount: 2,
        creation: { state: 'Unavailable' },
        extensionOnThisDevice: 'notJoined',
        joinRequests: [],
        vaults: [],
        mounts: [],
        recoveryPassphrases: [],
      }
      const ready: IdentityControlView = {
        kind: IdentityControlViewKind.Ready,
        snapshot,
      }
      vault.identityControl.view = ready
    }
    const options: PanelOptions = { prepare }
    const { view } = renderPanel([cloudProvider()], options)

    const rows = view.getAllByTestId('identity-panel-device')
    expect(rows).toHaveLength(2)
    const [shared, phone] = rows
    if (!shared || !phone) throw new Error('two device rows')
    expect(shared.textContent).toContain('Chrome on Mac')
    expect(
      within(shared).getByTestId('identity-panel-device-key-count').textContent,
    ).toContain('2')
    const apps = within(shared).getByTestId('identity-panel-device-apps')
    expect(apps.querySelectorAll('li')).toHaveLength(2)
    expect(apps.textContent).toContain('Nook Extension')
    expect(
      within(phone).queryAllByTestId('identity-panel-device-apps'),
    ).toHaveLength(0)
  })
})
