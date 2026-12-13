import { afterEach, beforeAll, describe, expect, test, vi } from 'vitest'
import { err, ok } from 'neverthrow'
import initNookWasm from '$app-wasm'
import { NativeVaultStorageFailure } from '$lib/runtime/storage-failure'
import { KeyringActionOutcome } from '$lib/vault/keyring-control.svelte'
import { ProviderConnectionActions } from '$lib/vault/providers.svelte'
import type { VaultState } from '$lib/vault.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

beforeAll(async () => {
  await initNookWasm()
})

afterEach(() => vi.restoreAllMocks())

/** A vault open on this browser whose staged provider connects cleanly. */
function connectedVault(): VaultState {
  const vault = VaultStateTestFixture.create()
  vault.isAuthenticated = true
  vi.spyOn(
    ProviderConnectionActions.prototype,
    'connectAndSyncStagedProvider',
  ).mockResolvedValue(true)
  return vault
}

describe('a provider added from vault settings', () => {
  test('creates the keyring log before the provider receives it', async () => {
    const vault = connectedVault()
    const order: string[] = []
    vi.spyOn(vault.keyringControl, 'refresh').mockImplementation(async () => {
      order.push('log created')
      return ok(KeyringActionOutcome.Completed)
    })
    vi.spyOn(vault.keyringControl, 'syncWithMounts').mockImplementation(
      async () => {
        order.push('log sent to mounts')
        return ok(KeyringActionOutcome.Completed)
      },
    )

    await vault.connectAndSyncStagedProvider()

    expect(order).toEqual(['log created', 'log sent to mounts'])
    expect(vault.errorMsg).toBe('')
  })

  test('reports a log that could not be created and sends nothing', async () => {
    const vault = connectedVault()
    vi.spyOn(vault.keyringControl, 'refresh').mockResolvedValue(
      err(new NativeVaultStorageFailure(new Error('provider unavailable'))),
    )
    const sync = vi.spyOn(vault.keyringControl, 'syncWithMounts')

    await vault.connectAndSyncStagedProvider()

    expect(sync).not.toHaveBeenCalled()
    expect(vault.errorMsg).not.toBe('')
  })
})
