import { fireEvent, render, within } from '@testing-library/svelte'
import { expect, test, vi } from 'vitest'
import { DeviceProtectionStatus } from '$app-wasm'
import { FirstRunStage } from '$lib/vault/state/ui.svelte'
import FirstRunVaultStep from '$lib/components/login/FirstRunVaultStep.svelte'
import FirstRunStorageStep from '$lib/components/login/FirstRunStorageStep.svelte'
import FirstRunSyncStep from '$lib/components/login/FirstRunSyncStep.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import en from '../../../../../nook-platform/nook-app-common/locales/en.json' with { type: 'json' }
import ru from '../../../../../nook-platform/nook-app-common/locales/ru.json' with { type: 'json' }

function storageChoice(locale = en) {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(locale)
  vault.isInitializing = false
  vault.firstRun = FirstRunStage.Storage
  return vault
}

test.each([DeviceProtectionStatus.Passkey, DeviceProtectionStatus.Pin])(
  'shows completed protection and an active storage decision for %s',
  (method) => {
    const vault = storageChoice()
    vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
    vault.deviceProtectionLockedStatus = method
    const view = render(FirstRunStorageStep, { vault })
    const progress = within(view.getByTestId('local-setup-progress'))
    expect(
      progress.getByRole('listitem', { current: 'step' }).textContent,
    ).toContain(en.first_run.guide.choose_storage)
    expect(
      progress.getByRole('listitem', { current: false }).textContent,
    ).toContain(en.first_run.guide.complete)
  },
)

test.each([en, ru])(
  'offers multi-device first without connecting until a choice is made',
  (locale) => {
    const vault = storageChoice(locale)
    const beginProvider = vi.spyOn(vault, 'beginProviderSetup')
    const view = render(FirstRunStorageStep, { vault })
    const labels = locale.first_run
    expect(
      view.getByRole('heading', { name: labels.storage_title }),
    ).toBeTruthy()
    const cloud = view.getByRole('button', {
      name: labels.guide.connect_cloud,
      description: labels.guide.discover_benefit,
    })
    const local = view.getByRole('button', { name: labels.guide.use_local })
    expect(
      cloud.compareDocumentPosition(local) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    expect(view.queryAllByTestId('first-run-providers')).toHaveLength(0)
    expect(vault.firstRun).toBe(FirstRunStage.Storage)
    expect(vault.providerDraft.type).toBe('local')
    expect(beginProvider).not.toHaveBeenCalled()
    expect(view.queryByRole('textbox')).toBeFalsy()
  },
)

test('local storage goes straight to naming and Back returns to the undecided storage choice', async () => {
  const vault = storageChoice()
  const beginProvider = vi.spyOn(vault, 'beginProviderSetup')
  const choice = render(FirstRunStorageStep, { vault })
  expect(choice.queryAllByTestId('first-run-milestone')).toHaveLength(0)
  expect(choice.queryAllByTestId('first-run-providers')).toHaveLength(0)
  await fireEvent.click(
    choice.getByRole('button', { name: en.first_run.guide.use_local }),
  )
  expect(vault.firstRun).toBe(FirstRunStage.LocalVault)
  choice.unmount()

  const naming = render(FirstRunVaultStep, { vault })
  expect(naming.getByDisplayValue('citadel')).toBeTruthy()
  await fireEvent.click(naming.getByTestId('setup-local-back'))
  expect(vault.firstRun).toBe(FirstRunStage.Storage)
  expect(vault.providerDraft.type).toBe('local')
  expect(beginProvider).not.toHaveBeenCalled()
})

test('recovery sync Back clears the staged provider', async () => {
  const vault = storageChoice()
  vault.firstRun = FirstRunStage.Sync
  const provider = render(FirstRunSyncStep, { vault })
  expect(
    provider.getByRole('heading', { name: en.first_run.sync_title }),
  ).toBeTruthy()
  expect(provider.getByTestId('first-run-milestone').textContent?.trim()).toBe(
    en.first_run.sync_selected,
  )
  expect(provider.getByText(en.provider_picker.google_drive)).toBeTruthy()
  expect(
    provider.getByRole('button', { name: en.provider_picker.s3 }),
  ).toBeTruthy()
  expect(provider.getByTestId('first-run-google-sign-in')).toBeTruthy()
  await fireEvent.click(provider.getByTestId('first-run-s3-option'))
  expect(provider.getByTestId('first-run-s3-setup')).toBeTruthy()
  await fireEvent.click(provider.getByTestId('first-run-sync-back'))
  expect(vault.firstRun).toBe(FirstRunStage.Storage)
  expect(vault.providerDraft.type).toBe('local')
})
