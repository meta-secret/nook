import { describe, expect, test } from 'vitest'
import { simpleReleaseArchive } from '$lib/app/release-archive'
import { VaultAppRouteCoordinator } from '$lib/app/vault-app-route-coordinator.svelte'
import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

function coordinator(isSimpleApplication = true) {
  const vault = VaultStateTestFixture.create()
  const request: ConstructorParameters<typeof VaultAppRouteCoordinator>[0] = {
    vault,
    isSimpleApplication,
    supportsExtension: true,
    isSentinelParticipantResponsePending: () => false,
    isSentinelParticipantKeyPending: () => false,
    finishPendingCreation: () => {},
  }
  return { vault, routes: new VaultAppRouteCoordinator(request) }
}

describe('leaving the extension connect page', () => {
  test('approving or declining returns to the keyrings, not into a vault', () => {
    const { vault, routes } = coordinator()

    routes.finishExtensionConnect()

    expect(vault.workspaceSection).toBe(WorkspaceSection.Keyrings)
    expect(window.location.pathname).toMatch(/\/identities$/)
    expect(routes.extensionConnectRoute).toBe(false)
  })

  test('home still goes into the vault', () => {
    const { vault, routes } = coordinator()

    routes.navigateHome()

    expect(vault.workspaceSection).toBe(WorkspaceSection.Vault)
    expect(window.location.pathname).toMatch(/\/vault$/)
  })
})

test('the unified development app keeps the release chooser public on client navigation', () => {
  const { routes } = coordinator(false)
  const previous = window.location.href
  try {
    window.history.pushState({}, '', '/releases/ru')
    routes.syncRoute()
    expect(routes.releasesPage).toBe(true)
  } finally {
    window.history.replaceState({}, '', previous)
  }
})

test('public chooser preserves the language of historical Russian bookmarks', () => {
  const original = window.location.href
  try {
    window.history.replaceState({}, '', '/releases/ru.html')
    expect(simpleReleaseArchive.matches).toBe(true)
    expect(simpleReleaseArchive.locale).toBe('ru')
    expect(simpleReleaseArchive.localizedHref('ru')).toBe('/releases/ru')
    expect(simpleReleaseArchive.localizedHref('en')).toBe('/releases/')
  } finally {
    window.history.replaceState({}, '', original)
  }
})

test.each(['/join', '/releases/v3.2.1/join'])(
  'route synchronization preserves the public join address %s without a payload',
  (path) => {
    const original = window.location.href
    try {
      window.history.replaceState({}, '', path + '?panel=versions')
      const { routes, vault } = coordinator()
      routes.syncRoute()
      expect(window.location.pathname).toBe(path)
      expect(window.location.search + window.location.hash).toBe('')
      expect(vault.enrollmentFromUrlPending).toBe(false)
      expect(vault.prefillEnrollmentCode).toBe('')
    } finally {
      window.history.replaceState({}, '', original)
    }
  },
)
