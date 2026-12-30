import { fireEvent, render } from '@testing-library/svelte'
import type { ComponentProps } from 'svelte'
import { afterEach, expect, test, vi } from 'vitest'
import * as wasm from '$app-wasm'
import { RecoveryView, simpleReleaseArchive } from '$lib/app/release-archive'
import StartupRecovery from '$lib/components/app/StartupRecovery.svelte'
import { SimpleRecoveryFixture } from '../simple-recovery-fixture'
import VaultMigrationGate from '$lib/components/VaultMigrationGate.svelte'
import { BOOTSTRAP_MESSAGES } from '../../../../nook-web-shared/src/generated/bootstrap-messages'

afterEach(() => vi.restoreAllMocks())

class RecoveryInspection {
  static observe() {
    const request = SimpleRecoveryFixture.request('/')
    const listing = simpleReleaseArchive.model(request.catalog_text)
    vi.spyOn(simpleReleaseArchive, 'load').mockResolvedValue(listing)
    return vi
      .spyOn(wasm, 'inspect_simple_local_formats')
      .mockResolvedValue(request.inventory)
  }
}

test('postponing leaves migration idle until explicit consent', async () => {
  const inspect = RecoveryInspection.observe()
  const migrate = vi
    .spyOn(wasm, 'migrate_simple_vault_generation')
    .mockRejectedValue(new Error('storage unavailable'))
  const messages = BOOTSTRAP_MESSAGES.ru
  const props: ComponentProps<typeof VaultMigrationGate> = {
    locale: 'ru',
    status: wasm.SimpleVaultMigrationStatus.MigrationRequired,
  }
  const view = render(VaultMigrationGate, props)
  expect(view.getByText(messages.migrationRetained)).toBeTruthy()
  const later = view.getByRole('button', { name: messages.migrationLater })
  await fireEvent.click(later)
  expect(view.getByRole('status').textContent).toContain(
    messages.migrationPostponed,
  )
  expect(migrate).not.toHaveBeenCalled()
  const reader = await view.findByTestId('matching-reader')
  expect(reader.textContent).toContain('Открыть в Nook v5.0.0')
  expect(view.queryByTestId('migration-reader')).toBeFalsy()
  expect(inspect).toHaveBeenCalledOnce()
  const upgrade = view.getByRole('button', { name: messages.migrationUpgrade })
  await fireEvent.click(upgrade)
  expect((await view.findByRole('alert')).textContent).toContain(
    messages.migrationFailed,
  )
  expect(migrate).toHaveBeenCalledOnce()
  expect(view.queryByText('storage unavailable')).toBeFalsy()
})

test('pending sync suppresses migration even when the metadata alone matches an upgrader', async () => {
  const inspect = RecoveryInspection.observe()
  const props: ComponentProps<typeof VaultMigrationGate> = {
    locale: 'en',
    status: wasm.SimpleVaultMigrationStatus.PendingOutbox,
  }
  const view = render(VaultMigrationGate, props)
  const reader = await view.findByTestId('matching-reader')
  expect(reader.getAttribute('href')).toBe('/releases/v5.0.0/')
  expect(view.queryByTestId('migration-reader')).toBeFalsy()
  expect(view.queryByRole('button')).toBeFalsy()
  expect(inspect).toHaveBeenCalledOnce()
})

test('failed startup offers separate links to verified archive targets without copying data', async () => {
  const inspect = RecoveryInspection.observe()
  const migrate = vi.spyOn(wasm, 'migrate_simple_vault_generation')
  const props: ComponentProps<typeof StartupRecovery> = {
    locale: 'en',
    view: RecoveryView.FailedCheck,
  }
  const view = render(StartupRecovery, props)
  const reader = await view.findByTestId('matching-reader')
  const review = view.getByTestId('migration-reader')
  expect(reader.textContent).toContain('Open in Nook v5.0.0')
  expect(reader.getAttribute('href')).toBe('/releases/v5.0.0/')
  expect(review.textContent).toContain('Review migration in Nook v4.0.0')
  expect(review.getAttribute('href')).toBe('/releases/v4.0.0/')
  expect(inspect).toHaveBeenCalledOnce()
  expect(migrate).not.toHaveBeenCalled()
})

test('unavailable local evidence leaves only recheck and archive browsing', async () => {
  const inspect = RecoveryInspection.observe()
  const unavailable: wasm.SimpleLocalInventory = { kind: 'unavailable' }
  inspect.mockResolvedValue(unavailable)
  const props: ComponentProps<typeof StartupRecovery> = {
    locale: 'en',
    view: RecoveryView.FailedCheck,
  }
  const view = render(StartupRecovery, props)
  expect(
    await view.findByText(
      'Local formats could not be checked in this browser.',
    ),
  ).toBeTruthy()
  expect(view.getByRole('link').getAttribute('href')).toBe('/releases/')
  expect(view.getByRole('button').textContent).toContain('Check again')
  expect(inspect).toHaveBeenCalledOnce()
})
