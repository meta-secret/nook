import { fireEvent, render } from '@testing-library/svelte'
import { expect, test, vi } from 'vitest'
import { NookVaultManager } from '$app-wasm'
import NewKeyringFlow from '$lib/components/keyrings/NewKeyringFlow.svelte'
import { MobileViewport } from '$lib/components/mobile-shell/mobile-shell.svelte'
import { NewKeyringStage, WorkspaceSection } from '$lib/vault/state/ui.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { en, ru } from '../../fixtures/locales'

test.each([en, ru])(
  'new keyring switches from passkey illustration to passphrase instructions',
  async (locale) => {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(locale)
    vault.openManager(new NookVaultManager())
    VaultStateTestFixture.runStorageImmediately(vault)
    vault.newKeyringName = 'Mobile QA'
    vault.newKeyring = NewKeyringStage.Key
    const view = render(NewKeyringFlow, { vault })
    const heading = view.getByRole('heading', { level: 1 })
    expect(heading.textContent).toContain(vault.newKeyringName)
    expect(heading.textContent).not.toContain(locale.workspace.key_kind_passkey)
    expect(view.getByTestId('first-run-key-diagram')).toBeTruthy()
    await fireEvent.click(
      view.getByTestId('device-protection-device-passphrase-choice'),
    )
    expect(view.queryByTestId('first-run-key-diagram')).toBeFalsy()
    expect(
      view.getByRole('heading', {
        name: locale.device_protection.device_passphrase_reveal_title,
      }),
    ).toBeTruthy()
  },
)

test.each([true, false])(
  'creating the first vault from More opens Secrets only on compact screens (%s)',
  async (compact) => {
    const viewport = vi
      .spyOn(MobileViewport.prototype, 'compact', 'get')
      .mockReturnValue(compact)
    try {
      const vault = VaultStateTestFixture.create()
      vault.translations = JSON.stringify(en)
      vault.isInitializing = false
      vault.newKeyring = NewKeyringStage.Ready
      vault.workspaceSection = WorkspaceSection.Settings
      const open = vi.spyOn(vault, 'openSection').mockImplementation(() => {})
      vi.spyOn(vault, 'createLocalVaultWithDeviceKeys').mockImplementation(
        async () => {
          vault.isAuthenticated = true
        },
      )
      const view = render(NewKeyringFlow, { vault })
      await fireEvent.click(view.getByTestId('new-keyring-create-vault'))
      expect(vault.newKeyring).toBe(NewKeyringStage.Off)
      if (compact)
        expect(open).toHaveBeenCalledExactlyOnceWith(WorkspaceSection.Vault)
      else expect(open).not.toHaveBeenCalled()
    } finally {
      viewport.mockRestore()
    }
  },
)
