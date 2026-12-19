import { fireEvent, render } from '@testing-library/svelte'
import { expect, test, vi } from 'vitest'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import MobileHeader from '$lib/components/mobile-shell/MobileHeader.svelte'
import MobileMore from '$lib/components/mobile-shell/MobileMore.svelte'
import {
  MobilePage,
  MobileShell,
  MobileSheet,
  MobileTab,
  type MobilePlace,
} from '$lib/components/mobile-shell/mobile-shell.svelte'
import { VaultWorkspaceActions } from '$lib/vault/ui'
import { WorkspaceSection } from '$lib/vault/state/ui.svelte'

import { en, ru } from '../../fixtures/locales'

function openMore(locale = en, page: MobilePage = MobilePage.Root) {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(locale)
  vault.isInitializing = false
  const shell = new MobileShell()
  const place: MobilePlace = { tab: MobileTab.More, page }
  return { vault, shell, view: render(MobileMore, { vault, shell, place }) }
}

test('More keeps browser controls together and routes vault management through the workspace', async () => {
  const open = vi
    .spyOn(VaultWorkspaceActions.prototype, 'openSection')
    .mockImplementation(() => {})
  try {
    const { view } = openMore()
    expect(view.getByTestId('header-language-select')).toBeTruthy()
    expect(view.getByTestId('keyring-app-logs').getAttribute('href')).toBe(
      '/logs',
    )
    expect(view.getByTestId('footer-privacy-link')).toBeTruthy()
    await fireEvent.click(view.getByTestId('mobile-manage-vaults'))
    expect(open).toHaveBeenCalledExactlyOnceWith(WorkspaceSection.Vaults)
  } finally {
    open.mockRestore()
  }
})

test('More requires confirmation before clearing data and starts with Cancel focused', async () => {
  const { vault, view } = openMore()
  const remove = vi.spyOn(vault, 'deleteLocalBrowserData').mockResolvedValue()
  await fireEvent.click(view.getByTestId('delete-local-vault-button'))
  const cancel = view.getByTestId('delete-local-vault-cancel')
  expect(document.activeElement).toBe(cancel)
  await fireEvent.click(cancel)
  expect(view.queryByTestId('delete-local-vault-confirm')).toBeFalsy()
  expect(remove).not.toHaveBeenCalled()
})

test('mobile vault management sends creation to the shell page', async () => {
  const vault = VaultStateTestFixture.create()
  vault.isInitializing = false
  const shell = new MobileShell()
  const place: MobilePlace = { tab: MobileTab.More, page: MobilePage.Vaults }
  const view = render(MobileMore, { vault, shell, place })
  await fireEvent.click(view.getByTestId('vault-admin-new-vault'))
  expect(shell.sheet).toBe(MobileSheet.NewVault)
  expect(view.queryByTestId('mobile-manage-vaults')).toBeFalsy()
})

test.each([en, ru])(
  'More translates legal links without changing their destinations',
  (locale) => {
    const { view } = openMore(locale)
    for (const [id, label, path] of [
      ['about', locale.workspace.mobile_about, '/'],
      ['privacy', locale.workspace.mobile_privacy, '/privacy.html'],
      ['terms', locale.workspace.mobile_terms, '/terms.html'],
    ] as const) {
      const link = view.getByTestId('footer-' + id + '-link')
      expect(link.textContent?.trim()).toBe(label)
      expect(link.getAttribute('href')).toBe(path)
    }
  },
)

test.each([en, ru])(
  'More leads with vaults and explains the keyring in Advanced',
  (locale) => {
    const { view } = openMore(locale)
    expect(
      view.getByRole('heading', { name: locale.workspace.section_vaults }),
    ).toBeTruthy()
    expect(
      view.queryByText(locale.workspace.mobile_keyring_explanation),
    ).toBeFalsy()
    view.unmount()
    const advanced = openMore(locale, MobilePage.Advanced)
    expect(
      advanced.view.getByText(locale.workspace.mobile_keyring_explanation),
    ).toBeTruthy()
  },
)

test.each([true, false])(
  'the unlocked header identifies the vault and separates actions with switching %s',
  async (canSwitchVault) => {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(en)
    const onKeyrings = vi.fn()
    const onLock = vi.fn()
    const onVaultActions = vi.fn()
    const view = render(MobileHeader, {
      vault,
      vaultName: 'Work',
      canSwitchVault,
      onKeyrings,
      onLock,
      onVaultActions,
    })
    expect(view.getByTestId('mobile-vault-name').textContent).toBe('Work')
    const options = view.getByRole('button', { name: /Work/ })
    expect(
      options.getAttribute('aria-label')?.includes(en.settings.more_options),
    ).toBe(!canSwitchVault)
    await fireEvent.click(options)
    expect(onKeyrings).toHaveBeenCalledOnce()
    expect(onLock).not.toHaveBeenCalled()
    expect(onVaultActions).not.toHaveBeenCalled()
    await fireEvent.click(view.getByTestId('mobile-vault-actions-btn'))
    expect(onVaultActions).toHaveBeenCalledOnce()
    await fireEvent.click(view.getByTestId('mobile-lock-btn'))
    expect(onLock).toHaveBeenCalledOnce()
  },
)
