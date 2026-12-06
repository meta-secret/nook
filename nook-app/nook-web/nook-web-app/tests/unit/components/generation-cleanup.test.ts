import { fireEvent, render, waitFor } from '@testing-library/svelte'
import { afterEach, expect, test, vi } from 'vitest'
import * as wasm from '$app-wasm'
import GenerationCleanup from '$lib/components/settings/GenerationCleanup.svelte'
import en from '../../../../../nook-platform/nook-app-common/locales/en.json' with { type: 'json' }
import { VaultStateTestFixture } from '../vault-state-test-fixture'

afterEach(() => vi.restoreAllMocks())

function renderCleanup() {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(en)
  return { view: render(GenerationCleanup, { vault }), vault }
}

test('hides cleanup while the browser has no eligible earlier copies', async () => {
  const eligibility = vi
    .spyOn(wasm, 'simple_vault_can_clean_generations')
    .mockResolvedValue(false)
  const clean = vi.spyOn(wasm, 'clean_simple_vault_generations')
  const { view } = renderCleanup()
  await waitFor(() => expect(eligibility).toHaveBeenCalledOnce())
  expect(view.queryByRole('button')).toBeFalsy()
  expect(clean).not.toHaveBeenCalled()
})

test('cancelling the warning preserves older copies and only confirmation requests removal', async () => {
  vi.spyOn(wasm, 'simple_vault_can_clean_generations').mockResolvedValue(true)
  const clean = vi
    .spyOn(wasm, 'clean_simple_vault_generations')
    .mockResolvedValue()
  const { view, vault } = renderCleanup()
  const action = { name: en.vault_migration.cleanup_action }
  await fireEvent.click(await view.findByRole('button', action))
  expect(view.getByText(en.vault_migration.cleanup_confirm)).toBeTruthy()
  expect(clean).not.toHaveBeenCalled()
  await fireEvent.click(view.getByRole('button', { name: en.common.cancel }))
  expect(view.queryByText(en.vault_migration.cleanup_confirm)).toBeFalsy()
  expect(clean).not.toHaveBeenCalled()
  await fireEvent.click(view.getByRole('button', action))
  await fireEvent.click(view.getByRole('button', action))
  await waitFor(() => expect(clean).toHaveBeenCalledOnce())
  await waitFor(() =>
    expect(vault.successMsg).toBe(en.vault_migration.cleanup_complete),
  )
  expect(view.queryByRole('button')).toBeFalsy()
})

test('surfaces a newly ineligible cleanup without reporting removal', async () => {
  vi.spyOn(wasm, 'simple_vault_can_clean_generations').mockResolvedValue(true)
  vi.spyOn(wasm, 'clean_simple_vault_generations').mockRejectedValue(
    new Error('pending uploads'),
  )
  const { view, vault } = renderCleanup()
  const action = { name: en.vault_migration.cleanup_action }
  await fireEvent.click(await view.findByRole('button', action))
  await fireEvent.click(view.getByRole('button', action))
  await waitFor(() =>
    expect(vault.errorMsg).toBe(en.vault_migration.cleanup_failed),
  )
  expect(vault.successMsg).toBe('')
})
