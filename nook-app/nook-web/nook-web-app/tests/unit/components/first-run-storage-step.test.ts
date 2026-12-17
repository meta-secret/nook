import { fireEvent, render, within } from '@testing-library/svelte'
import { afterEach, expect, test, vi } from 'vitest'
import { DeviceProtectionStatus } from '$app-wasm'
import { extensionSetupBrowser } from '$lib/app/extension-setup'
import { COMPACT_VIEWPORT } from '$lib/extension/installation-environment'
import {
  FirstRunExtensionStage,
  FirstRunStage,
} from '$lib/vault/state/ui.svelte'
import FirstRunVaultStep from '$lib/components/login/FirstRunVaultStep.svelte'
import FirstRunStorageStep from '$lib/components/login/FirstRunStorageStep.svelte'
import FirstRunSyncStep from '$lib/components/login/FirstRunSyncStep.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { en, ru } from '../../fixtures/locales'

afterEach(() => {
  document.documentElement.removeAttribute('data-nook-extension-runtime-id')
  vi.restoreAllMocks()
})

function freshlyProtected(locale = en) {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(locale)
  vault.isInitializing = false
  vault.firstRun = FirstRunStage.Storage
  return vault
}

/** Storage is chosen once the extension step is behind. */
function storageChoice(locale = en) {
  const vault = freshlyProtected(locale)
  vault.firstRunExtension = FirstRunExtensionStage.Passed
  return vault
}

function progressCaptions(list: HTMLElement) {
  const progress = within(list)
  return {
    current: progress.getByRole('listitem', { current: 'step' }).textContent,
    all: progress.getAllByRole('listitem').map((item) => item.textContent),
  }
}

test.each([en, ru])(
  'offers the browser extension right after protection, before storage',
  (locale) => {
    const vault = freshlyProtected(locale)
    const view = render(FirstRunStorageStep, { vault })
    const labels = locale.first_run
    expect(
      view.getByRole('heading', { name: labels.extension_title }),
    ).toBeTruthy()
    expect(view.queryAllByTestId('first-run-storage-step')).toHaveLength(0)
    const install = view.getByTestId('setup-extension-install')
    expect(install.textContent).toContain(labels.guide.extension_install)
    const benefitList = view.getByTestId('first-run-extension-benefits')
    const benefits = within(benefitList).getAllByRole('listitem')
    expect(benefits.map((item) => item.textContent?.trim())).toEqual([
      labels.guide.extension_sign_in,
      labels.guide.extension_save,
      labels.guide.extension_right_site,
    ])
    expect(
      benefitList.compareDocumentPosition(install) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    const skip = view.getByRole('button', {
      name: labels.guide.extension_skip,
      description: labels.guide.extension_later,
    })
    const section = within(view.getByTestId('first-run-extension-step'))
    expect(section.getAllByRole('button')).toEqual([install, skip])
    expect(section.queryByText(labels.or)).toBeFalsy()
    const progress = progressCaptions(view.getByTestId('local-setup-progress'))
    expect(progress.all).toHaveLength(3)
    expect(progress.all[1]).toContain(labels.guide.extension)
    expect(progress.all[2]).toContain(labels.guide.choose_storage)
    expect(progress.current).toContain('02')
    expect(progress.current).toContain(labels.guide.extension)
  },
)

test('skipping the extension goes to storage, and Back returns to the extension step', async () => {
  const vault = freshlyProtected()
  const view = render(FirstRunStorageStep, { vault })
  await fireEvent.click(view.getByTestId('setup-extension-continue'))
  expect(vault.firstRunExtension).toBe(FirstRunExtensionStage.Passed)
  expect(view.getByTestId('first-run-storage-step')).toBeTruthy()
  const progress = progressCaptions(view.getByTestId('local-setup-progress'))
  expect(progress.current).toContain('03')
  expect(progress.current).toContain(en.first_run.guide.choose_storage)

  await fireEvent.click(view.getByTestId('setup-local-back'))
  expect(vault.firstRunExtension).toBe(FirstRunExtensionStage.Offered)
  expect(view.getByTestId('first-run-extension-step')).toBeTruthy()
  expect(document.activeElement).toBe(
    view.getByTestId('setup-extension-continue'),
  )
  expect(vault.firstRun).toBe(FirstRunStage.Storage)
})

test('installing opens the extension store and moves on to storage', async () => {
  const vault = freshlyProtected()
  const open = vi
    .spyOn(extensionSetupBrowser, 'openExtensionInstaller')
    .mockResolvedValue()
  const view = render(FirstRunStorageStep, { vault })
  await fireEvent.click(view.getByTestId('setup-extension-install'))
  await vi.waitFor(() =>
    expect(view.getByTestId('first-run-storage-step')).toBeTruthy(),
  )
  expect(open).toHaveBeenCalledOnce()
  expect(vault.firstRunExtension).toBe(FirstRunExtensionStage.Passed)
})

test('a detected extension shows as installed and continues to storage', async () => {
  document.documentElement.setAttribute(
    'data-nook-extension-runtime-id',
    'abcdefghijklmnopabcdefghijklmnop',
  )
  const vault = freshlyProtected()
  const open = vi.spyOn(extensionSetupBrowser, 'openExtensionInstaller')
  const view = render(FirstRunStorageStep, { vault })
  expect(
    view.getByRole('heading', { name: en.first_run.extension_installed }),
  ).toBeTruthy()
  expect(view.queryAllByTestId('setup-extension-install')).toHaveLength(0)
  const next = view.getByRole('button', {
    name: en.first_run.identity_continue,
  })
  await fireEvent.click(next)
  expect(view.getByTestId('first-run-storage-step')).toBeTruthy()
  expect(open).not.toHaveBeenCalled()
})

test('a browser that cannot install the extension chooses storage right after protection', () => {
  const viewport = window.matchMedia(COMPACT_VIEWPORT)
  vi.spyOn(viewport, 'matches', 'get').mockReturnValue(true)
  vi.spyOn(window, 'matchMedia').mockReturnValue(viewport)
  const vault = freshlyProtected()
  const view = render(FirstRunStorageStep, { vault })
  expect(view.queryAllByTestId('first-run-extension-step')).toHaveLength(0)
  expect(view.getByTestId('first-run-storage-step')).toBeTruthy()
  const progress = progressCaptions(view.getByTestId('local-setup-progress'))
  expect(progress.all).toHaveLength(2)
  expect(progress.current).toContain(en.first_run.guide.choose_storage)
})

test('shows completed protection and extension steps and an active storage decision', () => {
  const vault = storageChoice()
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  vault.deviceProtectionLockedStatus = DeviceProtectionStatus.Passkey
  const view = render(FirstRunStorageStep, { vault })
  const progress = within(view.getByTestId('local-setup-progress'))
  expect(
    progress.getByRole('listitem', { current: 'step' }).textContent,
  ).toContain(en.first_run.guide.choose_storage)
  const done = progress.getAllByRole('listitem', { current: false })
  expect(done).toHaveLength(2)
  // Finished steps keep saying what was done, not only their number.
  expect(
    done.map((item) => item.querySelector('.caption-text')?.textContent),
  ).toEqual([en.first_run.guide.protect_device, en.first_run.guide.extension])
  for (const item of done) {
    expect(item.classList.contains('complete')).toBe(true)
    expect(item.textContent).toContain(en.first_run.guide.complete)
  }
})

test.each([en, ru])(
  'offers multi-device first without connecting until a choice is made',
  (locale) => {
    const vault = storageChoice(locale)
    const beginProvider = vi.spyOn(vault, 'beginProviderSetup')
    const view = render(FirstRunStorageStep, { vault })
    const labels = locale.first_run
    const section = within(view.getByTestId('first-run-storage-step'))
    const question = section.getByRole('heading', {
      name: labels.storage_title,
    })
    const benefit = section.getByText(labels.guide.discover_benefit)
    expect(
      question.compareDocumentPosition(benefit) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    const cloud = view.getByRole('button', {
      name: labels.guide.connect_cloud,
      description: labels.guide.discover_benefit,
    })
    const local = view.getByRole('button', {
      name: labels.guide.use_local,
      description: labels.guide.create_offline,
    })
    expect(
      benefit.compareDocumentPosition(cloud) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    expect(section.getAllByRole('button')).toEqual([cloud, local])
    expect(section.queryByText(labels.or)).toBeFalsy()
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
  const back = provider.getByTestId('first-run-sync-back')
  expect(back.textContent?.trim()).toBe(en.common.back)
  await fireEvent.click(back)
  expect(vault.firstRun).toBe(FirstRunStage.Storage)
  expect(vault.providerDraft.type).toBe('local')
})
