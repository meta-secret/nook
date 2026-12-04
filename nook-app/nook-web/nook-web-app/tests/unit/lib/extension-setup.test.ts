import { COMPACT_VIEWPORT } from '$lib/extension/installation-environment'
import { afterEach, describe, expect, test, vi } from 'vitest'
import { NookBrowserExtensionInstallation } from '$app-wasm'
import {
  ExtensionSetupOfferKind,
  extensionInstallationFor,
  extensionSetupBrowser,
} from '$lib/app/extension-setup'
import { ExtensionSetupOfferModel } from '$lib/app/extension-setup-offer.svelte'
import { I18N_KEYS } from '$web-shared/generated/i18n-keys'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

afterEach(() => {
  document.documentElement.removeAttribute('data-nook-extension-runtime-id')
  vi.restoreAllMocks()
})

describe('connected extension tile', () => {
  test('says so when the extension panel did not open, and stays quiet when it did', async () => {
    const vault = VaultStateTestFixture.create()
    const open = vi.spyOn(extensionSetupBrowser, 'openExtensionSidePanel')
    const offer = new ExtensionSetupOfferModel({ vault, supported: true })

    open.mockResolvedValueOnce(true)
    await offer.openSidePanel()
    expect(vault.errorMsg).toBe('')

    open.mockResolvedValueOnce(false)
    await offer.openSidePanel()
    expect(vault.errorMsg).toBe(
      vault.t(I18N_KEYS.ExtensionSetupVaultPanelFailed),
    )
  })
})

describe('extension in this browser', () => {
  test('updates the checklist and open vault together at the compact breakpoint and stops on teardown', () => {
    const vault = VaultStateTestFixture.create()
    vault.isAuthenticated = true
    const viewport = window.matchMedia(COMPACT_VIEWPORT)
    const compact = vi.spyOn(viewport, 'matches', 'get').mockReturnValue(false)
    const media = vi.spyOn(window, 'matchMedia').mockReturnValue(viewport)
    const model = new ExtensionSetupOfferModel({ vault, supported: true })
    const stop = model.follow()
    const expectInstallation = (expected: NookBrowserExtensionInstallation) => {
      expect(extensionInstallationFor(model.browser)).toBe(expected)
      expect(extensionInstallationFor(model.offer)).toBe(expected)
    }
    try {
      expect(media).toHaveBeenCalledWith(COMPACT_VIEWPORT)
      expectInstallation(NookBrowserExtensionInstallation.NotInstalled)
      compact.mockReturnValue(true)
      viewport.dispatchEvent(new Event('change'))
      expectInstallation(NookBrowserExtensionInstallation.NotOffered)
      compact.mockReturnValue(false)
      viewport.dispatchEvent(new Event('change'))
      expectInstallation(NookBrowserExtensionInstallation.NotInstalled)
      compact.mockReturnValue(true)
      document.documentElement.setAttribute(
        'data-nook-extension-runtime-id',
        'extension-1',
      )
      viewport.dispatchEvent(new Event('change'))
      expectInstallation(NookBrowserExtensionInstallation.Installed)
    } finally {
      stop()
    }
    document.documentElement.removeAttribute('data-nook-extension-runtime-id')
    viewport.dispatchEvent(new Event('change'))
    expectInstallation(NookBrowserExtensionInstallation.Installed)
  })

  test('is known to the keyring checklist before any vault opens', () => {
    const vault = VaultStateTestFixture.create()
    vault.isAuthenticated = false
    document.documentElement.setAttribute(
      'data-nook-extension-runtime-id',
      'abcdefghijklmnopabcdefghijklmnop',
    )
    const offer = new ExtensionSetupOfferModel({ vault, supported: true })

    offer.refresh()

    expect(extensionInstallationFor(offer.browser)).toBe(
      NookBrowserExtensionInstallation.Installed,
    )
    // The open vault's own offer waits for a vault.
    expect(offer.offer.kind).toBe(ExtensionSetupOfferKind.Hidden)
  })

  test('is not offered where the application ships no extension', () => {
    const vault = VaultStateTestFixture.create()
    const offer = new ExtensionSetupOfferModel({ vault, supported: false })

    offer.refresh()

    expect(extensionInstallationFor(offer.browser)).toBe(
      NookBrowserExtensionInstallation.NotOffered,
    )
  })
})
