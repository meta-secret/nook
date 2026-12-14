import { fireEvent, render } from '@testing-library/svelte'
import { afterEach, expect, test, vi } from 'vitest'
import * as wasm from '$app-wasm'
import { simpleReleaseArchive } from '$lib/app/release-archive'
import VaultMigrationGate from '$lib/components/VaultMigrationGate.svelte'
import { BOOTSTRAP_MESSAGES } from '../../../../nook-web-shared/src/generated/bootstrap-messages'

afterEach(() => vi.restoreAllMocks())

test('postponing leaves migration idle until explicit consent', async () => {
  vi.spyOn(simpleReleaseArchive, 'available').mockResolvedValue(true)
  const migrate = vi
    .spyOn(wasm, 'migrate_simple_vault_generation')
    .mockRejectedValue(new Error('storage unavailable'))
  const messages = BOOTSTRAP_MESSAGES.ru
  const view = render(VaultMigrationGate, {
    messages,
    status: wasm.SimpleVaultMigrationStatus.MigrationRequired,
  })
  expect(view.getByText(messages.migrationRetained)).toBeTruthy()
  const later = view.getByRole('button', { name: messages.migrationLater })
  await fireEvent.click(later)
  expect(view.getByRole('status').textContent).toContain(
    messages.migrationPostponed,
  )
  expect(migrate).not.toHaveBeenCalled()
  const upgrade = view.getByRole('button', { name: messages.migrationUpgrade })
  await fireEvent.click(upgrade)
  expect((await view.findByRole('alert')).textContent).toContain(
    messages.migrationFailed,
  )
  expect(migrate).toHaveBeenCalledOnce()
  expect(view.queryByText('storage unavailable')).toBeFalsy()
})
