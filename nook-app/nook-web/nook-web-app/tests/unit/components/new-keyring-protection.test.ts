import { fireEvent, render } from '@testing-library/svelte'
import { expect, test } from 'vitest'
import { NookVaultManager } from '$app-wasm'
import NewKeyringFlow from '$lib/components/keyrings/NewKeyringFlow.svelte'
import { NewKeyringStage } from '$lib/vault/state/ui.svelte'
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
