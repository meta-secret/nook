import { afterEach, describe, expect, test, vi } from 'vitest'
import {
  WorkspaceNavigationFailureKind,
  WorkspaceRoute,
  WorkspaceRouteLookupKind,
  WorkspaceLocation,
  WorkspacePath,
} from '$lib/app/workspace-route'
import {
  unlockLocation,
  UnlockPageKind,
  type UnlockPage,
} from '$lib/components/identities/card-unlock'
import { VaultWorkspaceActions } from '$lib/vault/ui'
import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
import {
  WorkspacePageScope,
  ManagementEntry,
  type ManagementOrigin,
  WorkspaceNavigation,
} from '$lib/components/workspace/manage-nav'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import {
  VaultStorageFailure,
  VaultStorageFailureKind,
} from '$lib/runtime/storage-failure'
import { err } from 'neverthrow'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

afterEach(() => {
  window.history.replaceState({}, '', '/')
  vi.restoreAllMocks()
  vi.unstubAllEnvs()
})

describe('workspace routes', () => {
  test('keeps only the cloud-picker intent on setup and clears it for the ready screen', () => {
    window.history.replaceState({}, '', '/setup?step=cloud&unused=value')
    expect(WorkspaceLocation.current(WorkspaceRoute.Setup).path).toBe(
      '/setup?step=cloud',
    )
    expect(WorkspaceLocation.current(WorkspaceRoute.Vault).path).toBe('/vault')
    expect(new WorkspaceLocation(WorkspaceRoute.Setup).navigate().isOk()).toBe(
      true,
    )
    expect(window.location.search).toBe('')
    expect(WorkspaceLocation.cloudSetup.navigate().isOk()).toBe(true)
    expect(window.location.search).toBe('?step=cloud')
  })

  test('only the checklist cloud picker retains the keyring return destination', () => {
    expect(WorkspaceLocation.keyringCloudSetup.navigate().isOk()).toBe(true)
    const location = WorkspaceLocation.current(WorkspaceRoute.Setup)
    expect(location.path).toBe('/setup?step=cloud&from=keyring')
    expect(location.cloudPicker).toBe(true)
    expect(location.fromKeyring).toBe(true)
    expect(WorkspaceLocation.current(WorkspaceRoute.Sync).path).toBe(
      '/identity/sync',
    )
    expect(WorkspaceLocation.cloudSetup.navigate().isOk()).toBe(true)
    expect(WorkspaceLocation.current(WorkspaceRoute.Setup).fromKeyring).toBe(
      false,
    )
  })

  test.each([
    [WorkspaceLocation.overviewCloudSetup, '/setup?step=cloud&from=overview'],
    [WorkspaceLocation.keyringImport, '/vault/import?from=keyring'],
    [
      WorkspaceLocation.overviewAddDevice,
      '/identity/devices/add?from=overview',
    ],
  ] as const)(
    'retains a supported return destination at %s',
    (location, path) => {
      expect(location.navigate().isOk()).toBe(true)
      expect(WorkspaceLocation.current(location.route).path).toBe(path)
    },
  )

  test('unlocking preserves a direct import link unless the card starts a new import', () => {
    window.history.replaceState({}, '', '/vault/import')
    const resumed: UnlockPage = {
      kind: UnlockPageKind.Route,
      route: WorkspaceRoute.Import,
    }
    const card: UnlockPage = { kind: UnlockPageKind.KeyringImport }
    expect(unlockLocation(resumed).path).toBe('/vault/import')
    expect(unlockLocation(card).path).toBe('/vault/import?from=keyring')
    window.history.replaceState({}, '', '/vault/import?from=keyring')
    expect(unlockLocation(resumed).path).toBe('/vault/import?from=keyring')
  })

  test('direct imports and unknown return destinations keep the vault default', () => {
    window.history.replaceState({}, '', '/vault/import?from=overview')
    expect(WorkspaceLocation.current(WorkspaceRoute.Import).path).toBe(
      '/vault/import',
    )
    window.history.replaceState({}, '', '/setup?step=cloud&from=elsewhere')
    expect(WorkspaceLocation.current(WorkspaceRoute.Setup).path).toBe(
      '/setup?step=cloud',
    )
  })

  test.each([
    ['/', WorkspaceRoute.Vault],
    ['/app/', WorkspaceRoute.Vault],
    ['/vault', WorkspaceRoute.Vault],
    ['/setup/', WorkspaceRoute.Setup],
    ['/simple/setup', WorkspaceRoute.Setup],
    ['/identities', WorkspaceRoute.Identities],
    ['/identity/keys', WorkspaceRoute.Keys],
    ['/identity/vaults/', WorkspaceRoute.Vaults],
    ['/identity/settings', WorkspaceRoute.Settings],
    ['/identity/devices', WorkspaceRoute.Devices],
    ['/identity/devices/add', WorkspaceRoute.AddDevice],
    ['/identity/sync', WorkspaceRoute.Sync],
    ['/vault/import', WorkspaceRoute.Import],
    ['/simple/identity/keys', WorkspaceRoute.Keys],
    ['/help', WorkspaceRoute.Help],
  ])('maps %s to its workspace', (pathname, route) => {
    expect(new WorkspacePath(pathname).route).toEqual({
      kind: WorkspaceRouteLookupKind.Workspace,
      route,
    })
  })

  test.each([
    ['/devices-access/', WorkspaceRoute.Keys],
    ['/simple/devices-access', WorkspaceRoute.Keys],
    ['/admin', WorkspaceRoute.Vaults],
    ['/onboard', WorkspaceRoute.AddDevice],
    ['/vault/devices', WorkspaceRoute.Devices],
    ['/vault/sync', WorkspaceRoute.Sync],
    ['/settings', WorkspaceRoute.Settings],
    ['/sentinel/settings', WorkspaceRoute.Settings],
  ])('keeps the earlier %s path working', (pathname, route) => {
    expect(new WorkspacePath(pathname).route).toEqual({
      kind: WorkspaceRouteLookupKind.Workspace,
      route,
    })
  })

  test('classifies unknown paths without guessing a workspace', () => {
    expect(new WorkspacePath('/vault/private-id').route).toEqual({
      kind: WorkspaceRouteLookupKind.Unknown,
    })
  })

  test.each([
    [WorkspaceRoute.Vault, '/vault'],
    [WorkspaceRoute.Setup, '/setup'],
    [WorkspaceRoute.Identities, '/identities'],
    [WorkspaceRoute.Keys, '/identity/keys'],
    [WorkspaceRoute.Vaults, '/identity/vaults'],
    [WorkspaceRoute.Settings, '/identity/settings'],
    [WorkspaceRoute.Devices, '/identity/devices'],
    [WorkspaceRoute.AddDevice, '/identity/devices/add'],
    [WorkspaceRoute.Sync, '/identity/sync'],
    [WorkspaceRoute.Import, '/vault/import'],
    [WorkspaceRoute.Help, '/help'],
  ])('builds the canonical %s path', (route, path) => {
    expect(new WorkspaceLocation(route).path).toBe(path)
  })

  test('pushes a changed location and dispatches one popstate event', () => {
    window.history.replaceState({}, '', '/vault')
    const popstate = vi.fn()
    window.addEventListener('popstate', popstate, { once: true })

    const navigation = new WorkspaceLocation(WorkspaceRoute.Help).navigate()

    expect(navigation.isOk()).toBe(true)
    expect(window.location.pathname).toBe('/help')
    expect(popstate).toHaveBeenCalledOnce()
  })

  test('does not write history or dispatch when already at the destination', () => {
    window.history.replaceState({}, '', '/help')
    const pushState = vi.spyOn(window.history, 'pushState')
    const dispatchEvent = vi.spyOn(window, 'dispatchEvent')

    const navigation = new WorkspaceLocation(WorkspaceRoute.Help).navigate()

    expect(navigation.isOk()).toBe(true)
    expect(pushState).not.toHaveBeenCalled()
    expect(dispatchEvent).not.toHaveBeenCalled()
  })

  test.each(['history', 'event'])(
    'returns a typed failure for a %s failure',
    (stage) => {
      window.history.replaceState({}, '', '/vault')
      if (stage === 'history') {
        vi.spyOn(window.history, 'pushState').mockImplementation(() => {
          throw new Error('history failed')
        })
      } else {
        vi.spyOn(window, 'dispatchEvent').mockImplementation(() => {
          throw new Error('event failed')
        })
      }

      const navigation = new WorkspaceLocation(WorkspaceRoute.Help).navigate()

      expect(
        navigation.isErr() ? navigation.error.kind : navigation.value,
      ).toBe(WorkspaceNavigationFailureKind.HistoryUpdateFailed)
    },
  )

  // Simple and Sentinel build with a relative Vite base, so one bundle runs at
  // a domain root and under /simple/ or /sentinel/ in the preview harness.
  test.each([
    ['/identity/devices', '/identity/keys'],
    ['/vault/sync', '/identity/keys'],
    ['/simple/identity/devices', '/simple/identity/keys'],
    ['/sentinel', '/sentinel/identity/keys'],
  ])('builds an absolute path from %s under a relative base', (from, path) => {
    vi.stubEnv('BASE_URL', './')
    window.history.replaceState({}, '', from)

    expect(new WorkspaceLocation(WorkspaceRoute.Keys).path).toBe(path)
  })

  test('moving between nested pages never stacks route segments', () => {
    vi.stubEnv('BASE_URL', './')
    window.history.replaceState({}, '', '/identity/devices')

    for (const route of [
      WorkspaceRoute.Sync,
      WorkspaceRoute.Settings,
      WorkspaceRoute.Import,
      WorkspaceRoute.Vault,
    ]) {
      expect(new WorkspaceLocation(route).navigate().isOk()).toBe(true)
    }

    expect(window.location.pathname).toBe('/vault')
  })

  test.each(['v3.0.1', 'v12.3.47-rc.1+build.5'])(
    'keeps deep links and setup navigation on the exact release %s',
    (tag) => {
      vi.stubEnv('BASE_URL', './')
      const base = `/releases/${tag}`
      window.history.replaceState({}, '', `${base}/identity/devices`)
      expect(new WorkspacePath(window.location.pathname).route).toEqual({
        kind: WorkspaceRouteLookupKind.Workspace,
        route: WorkspaceRoute.Devices,
      })
      expect(WorkspaceLocation.keyringCloudSetup.navigate().isOk()).toBe(true)
      expect(window.location.pathname).toBe(`${base}/setup`)
      expect(window.location.search).toBe('?step=cloud&from=keyring')
      expect(new WorkspaceLocation(WorkspaceRoute.Keys).path).toBe(
        `${base}/identity/keys`,
      )
    },
  )

  test.each(['/releases/v3', '/releases/v3.0.1other', '/foo/releases/v3.0.1'])(
    'does not recognize %s as a release mount',
    (prefix) => {
      vi.stubEnv('BASE_URL', './')
      expect(new WorkspacePath(`${prefix}/setup`).route.kind).toBe(
        WorkspaceRouteLookupKind.Unknown,
      )
    },
  )
})

describe('workspace navigation', () => {
  const direct: ManagementOrigin = { kind: ManagementEntry.Direct }

  test('a direct import returns to the vault unless opened from a keyring', () => {
    const imports = new WorkspaceNavigation(WorkspaceSection.Import)
    const back = imports.back(direct)
    expect(back.section).toBe(WorkspaceSection.Vault)
    expect(back.labelKey).toBe(I18N_KEYS.WorkspaceBackToVault)

    const vault = new WorkspaceNavigation(WorkspaceSection.Vault)
    const origin = vault.enteringManagement(direct)
    expect(WorkspaceLocation.keyringImport.navigate().isOk()).toBe(true)
    const keyring = imports.back(origin)
    expect(keyring.section).toBe(WorkspaceSection.Identities)
    expect(keyring.labelKey).toBe(I18N_KEYS.WorkspaceBackToIdentities)
  })

  test('a device detour keeps the management origin separate from the invitation URL', () => {
    const sync = new WorkspaceNavigation(WorkspaceSection.Sync)
    const invite = new WorkspaceNavigation(WorkspaceSection.AddDevice)
    const overview = new WorkspaceNavigation(WorkspaceSection.Overview)
    const origin = overview.enteringManagement(direct)
    expect(sync.back(direct).section).toBe(WorkspaceSection.Identities)
    expect(invite.back(origin).section).toBe(WorkspaceSection.Identities)
    const resumed = sync.back(invite.enteringManagement(origin))
    expect(resumed.section).toBe(WorkspaceSection.Overview)
    expect(resumed.labelKey).toBe(I18N_KEYS.CommonBack)

    expect(WorkspaceLocation.overviewAddDevice.navigate().isOk()).toBe(true)
    expect(invite.back(direct).section).toBe(WorkspaceSection.Overview)
  })

  test('switching management pages preserves a return to setup and the current page title', () => {
    const setup = new WorkspaceNavigation(WorkspaceSection.Setup)
    const devices = new WorkspaceNavigation(WorkspaceSection.Devices)
    const settings = new WorkspaceNavigation(WorkspaceSection.Settings)
    const origin = setup.enteringManagement(direct)
    const back = settings.back(devices.enteringManagement(origin))
    expect(back.section).toBe(WorkspaceSection.Setup)
    expect(back.labelKey).toBe(I18N_KEYS.CommonBack)
    expect(settings.page.scope).toBe(WorkspacePageScope.Identity)
    expect(settings.page).toHaveProperty(
      'titleKey',
      I18N_KEYS.IdentityMenuBrowser,
    )
  })
})

describe('workspace route application', () => {
  test('opening a section clears the standalone page even on an unchanged URL', () => {
    const vault = VaultStateTestFixture.create()
    const actions = new VaultWorkspaceActions(vault)
    actions.openHelp()
    expect(vault.helpOpen).toBe(true)
    actions.openAccessCheck()
    expect(vault.helpOpen).toBe(false)
    expect(vault.accessCheckOpen).toBe(true)

    const keys = new WorkspaceLocation(WorkspaceRoute.Keys)
    expect(keys.navigate().isOk()).toBe(true)
    actions.openSection(WorkspaceSection.Keys)
    expect(vault.workspaceSection).toBe(WorkspaceSection.Keys)
    expect(vault.accessCheckOpen).toBe(false)
  })

  test('failed history updates leave the current page active and surface an error', () => {
    const vault = VaultStateTestFixture.create()
    const actions = new VaultWorkspaceActions(vault)
    actions.openSection(WorkspaceSection.Devices)
    vi.spyOn(window.history, 'pushState').mockImplementation(() => {
      throw new Error('history failed')
    })

    actions.openHelp()
    expect(vault.workspaceSection).toBe(WorkspaceSection.Devices)
    expect(vault.helpOpen).toBe(false)
    expect(vault.errorMsg).toBe(vault.t(I18N_KEYS.ErrorsVaultGeneric))
  })

  test('a page opened by URL before the engine opens reads nothing yet', async () => {
    const vault = VaultStateTestFixture.create()
    const refreshDevice = vi.spyOn(vault, 'refreshDeviceState')
    const refreshCatalog = vi.spyOn(vault, 'refreshLocalVaultCatalog')
    const importPage: Parameters<
      InstanceType<typeof VaultWorkspaceActions>['applyWorkspaceRoute']
    >[0] = { route: WorkspaceRoute.Import }

    new VaultWorkspaceActions(vault).applyWorkspaceRoute(importPage)
    await Promise.resolve()

    expect(vault.hasManager).toBe(false)
    expect(refreshDevice).not.toHaveBeenCalled()
    expect(refreshCatalog).not.toHaveBeenCalled()
    expect(vault.errorMsg).toBe('')
  })

  test('a session without device authorization opens a page without a device-key error', async () => {
    const vault = VaultStateTestFixture.create()
    vi.spyOn(vault, 'hasManager', 'get').mockReturnValue(true)
    vi.spyOn(vault, 'refreshLocalVaultCatalog').mockResolvedValue(
      err(new VaultStorageFailure(VaultStorageFailureKind.TimedOut)),
    )
    const deviceRefresh = vi
      .spyOn(vault, 'refreshDeviceState')
      .mockResolvedValue(
        err(
          new VaultStorageFailure(
            VaultStorageFailureKind.DeviceAuthorizationRequired,
          ),
        ),
      )
    const syncPage: Parameters<
      InstanceType<typeof VaultWorkspaceActions>['applyWorkspaceRoute']
    >[0] = { route: WorkspaceRoute.Sync }

    new VaultWorkspaceActions(vault).applyWorkspaceRoute(syncPage)
    await vi.waitFor(() => expect(deviceRefresh).toHaveBeenCalled())
    await new Promise((resolve) => setTimeout(resolve, 0))

    expect(vault.errorMsg).toBe(
      vault.t(
        new VaultStorageFailure(VaultStorageFailureKind.TimedOut)
          .translationKey,
      ),
    )
  })
})
