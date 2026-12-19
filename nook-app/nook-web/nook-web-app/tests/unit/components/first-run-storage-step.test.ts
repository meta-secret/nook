import { fireEvent, render, within } from '@testing-library/svelte'
import { afterEach, expect, test, vi } from 'vitest'
import { DeviceProtectionStatus } from '$app-wasm'
import { FirstRunStage } from '$lib/vault/state/ui.svelte'
import { FirstRunActions } from '$lib/vault/first-run'
import FirstRunStorageStep from '$lib/components/login/FirstRunStorageStep.svelte'
import FirstRunSyncStep from '$lib/components/login/FirstRunSyncStep.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { en, ru } from '../../fixtures/locales'

afterEach(() => {
  vi.restoreAllMocks()
})

function storageChoice(locale = en) {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(locale)
  vault.isInitializing = false
  vault.firstRun = FirstRunStage.Storage
  return vault
}

test('the storage choice is the second and last local setup step, after protection', () => {
  const vault = storageChoice()
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  vault.deviceProtectionLockedStatus = DeviceProtectionStatus.Passkey
  const view = render(FirstRunStorageStep, { vault })
  const progress = within(view.getByTestId('local-setup-progress'))
  const items = progress.getAllByRole('listitem')
  expect(items).toHaveLength(2)
  const current = progress.getByRole('listitem', { current: 'step' })
  expect(current.textContent).toContain('02')
  expect(current.textContent).toContain(en.first_run.guide.choose_storage)
  const [done] = progress.getAllByRole('listitem', { current: false })
  expect(done?.querySelector('.caption-text')?.textContent).toBe(
    en.first_run.guide.protect_device,
  )
  expect(done?.classList.contains('complete')).toBe(true)
  expect(view.queryByTestId('setup-step-meter')).toBeFalsy()
  expect(view.queryAllByTestId('first-run-extension-step')).toHaveLength(0)
})

test.each([en, ru])(
  'leads with cloud sync and offers keeping the vault on this device',
  (locale) => {
    const vault = storageChoice(locale)
    const beginProvider = vi.spyOn(vault, 'beginProviderSetup')
    const view = render(FirstRunStorageStep, { vault })
    const labels = locale.first_run
    const section = within(view.getByTestId('first-run-storage-step'))
    const question = section.getByRole('heading', {
      name: labels.storage_title,
    })
    const benefit = section.getByText(labels.storage_cloud_description)
    expect(
      question.compareDocumentPosition(benefit) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    const cloud = view.getByRole('button', {
      name: labels.guide.sync_with_cloud,
      description:
        labels.storage_recommended + ' ' + labels.storage_cloud_description,
    })
    expect(section.getByText(labels.storage_recommended)).toBe(
      within(cloud).getByTestId('setup-cloud-recommended'),
    )
    expect(cloud.contains(benefit)).toBe(true)
    const local = view.getByRole('button', {
      name: labels.guide.use_local,
      description:
        labels.storage_local_description + ' ' + labels.storage_warning,
    })
    const divider = section.getByTestId('setup-storage-or')
    expect(divider.textContent?.trim()).toBe(labels.or)
    expect(divider.getAttribute('aria-hidden')).toBe('true')
    expect(cloud.nextElementSibling).toBe(divider)
    expect(divider.nextElementSibling).toBe(local)
    const warning = section.getByTestId('setup-local-warning')
    expect(local.contains(warning)).toBe(true)
    expect(section.getByText(labels.storage_warning).closest('[id]')).toBe(
      warning,
    )
    expect(warning.querySelector('svg')?.getAttribute('aria-hidden')).toBe(
      'true',
    )
    expect(view.queryByRole('switch')).toBeFalsy()
    expect(cloud.dataset.testid).toBe('setup-start-cloud')
    expect(local.dataset.testid).toBe('setup-open-vault')
    expect(section.getAllByRole('button')).toEqual([cloud, local])
    expect(vault.firstRun).toBe(FirstRunStage.Storage)
    expect(vault.providerDraft.type).toBe('local')
    expect(beginProvider).not.toHaveBeenCalled()
    expect(view.queryByRole('textbox')).toBeFalsy()
  },
)

test.each([en, ru])(
  'Back leaves without committing either choice and stays unavailable while verifying',
  async (locale) => {
    const vault = storageChoice(locale)
    vault.isVerifying = true
    const onBack = vi.fn()
    const commitProtection = vi.fn(async () => true)
    const view = render(FirstRunStorageStep, {
      vault,
      onBack,
      commitProtection,
    })
    const back = view.getByRole('button', { name: locale.common.back })
    for (const choice of [
      back,
      view.getByTestId('setup-start-cloud'),
      view.getByTestId('setup-open-vault'),
    ]) {
      expect(choice.matches(':disabled')).toBe(true)
      await fireEvent.click(choice)
    }
    expect(onBack).not.toHaveBeenCalled()
    vault.isVerifying = false
    await vi.waitFor(() => expect(back.matches(':disabled')).toBe(false))
    await fireEvent.click(back)
    expect(onBack).toHaveBeenCalledOnce()
    expect(commitProtection).not.toHaveBeenCalled()
    expect(vault.firstRun).toBe(FirstRunStage.Storage)
  },
)

test('cloud sync opens the cloud picker step', async () => {
  const vault = storageChoice()
  const view = render(FirstRunStorageStep, { vault })
  await fireEvent.click(view.getByTestId('setup-start-cloud'))
  expect(vault.firstRun).toBe(FirstRunStage.Discover)
})

test('keeping it on this device creates the vault at once, without a naming step', async () => {
  const vault = storageChoice()
  let finish = () => {}
  const create = vi
    .spyOn(FirstRunActions.prototype, 'createLocalVault')
    .mockImplementation(
      () => new Promise<void>((resolve) => (finish = resolve)),
    )
  const view = render(FirstRunStorageStep, { vault })
  await fireEvent.click(view.getByTestId('setup-open-vault'))
  expect(create).toHaveBeenCalledOnce()
  const local = view.getByTestId('setup-open-vault')
  expect(local.textContent).toContain(en.login.creating_vault)
  expect(local.getAttribute('aria-busy')).toBe('true')
  expect(
    view.getByRole('button', {
      name: en.login.creating_vault,
      description:
        en.first_run.storage_local_description +
        ' ' +
        en.first_run.storage_warning,
    }),
  ).toBe(local)
  expect(local.matches(':disabled')).toBe(true)
  expect(view.getByTestId('setup-start-cloud').matches(':disabled')).toBe(true)
  expect(view.queryByRole('textbox')).toBeFalsy()
  await fireEvent.click(local)
  expect(create).toHaveBeenCalledOnce()
  finish()
  await vi.waitFor(() =>
    expect(view.getByTestId('setup-open-vault').textContent).toContain(
      en.first_run.guide.use_local,
    ),
  )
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
  const back = provider.getByTestId('first-run-sync-back')
  expect(back.textContent?.trim()).toBe(en.common.back)
  await fireEvent.click(back)
  expect(vault.firstRun).toBe(FirstRunStage.Storage)
  expect(vault.providerDraft.type).toBe('local')
})
