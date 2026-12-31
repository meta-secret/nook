import { describe, expect, test } from 'vitest'
import {
  compare_vault_sync,
  NookManagerStoreScope,
  NookProviderSyncRevision,
  update_provider_sync_metadata,
  vault_content_hash,
  type AuthProvidersSnapshot,
  type NookFailure,
  type ProviderSyncCheckpoint,
} from '$app-wasm'
import { NookFailureFixture } from '../nook-failure-fixture'
import { ProviderRowFixture } from '../provider-fixtures'

describe('vault sync generated-package ABI', () => {
  const absent = ''
  const scalar = 'not a vault'
  const malformed = 'version: ['
  const cause: NookFailure = {
    kind: 'vault',
    detail: { kind: 'vaultFormat', detail: 'yamlMissingSections' },
  }
  const rejection = NookFailureFixture.matching(cause)
  const emptyHash =
    'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855'

  test('comparison rejects identical or one-sided invalid snapshots', () => {
    expect(() => compare_vault_sync(scalar, scalar)).toThrow(
      expect.objectContaining(rejection),
    )
    expect(() => compare_vault_sync(malformed, absent)).toThrow(
      expect.objectContaining(rejection),
    )
    expect(() => compare_vault_sync(absent, malformed)).toThrow(
      expect.objectContaining(rejection),
    )
    expect(compare_vault_sync(absent, absent)).toBe('unchanged')
  })

  test('only absent snapshots have the empty digest', () => {
    expect(() => vault_content_hash(malformed)).toThrow(
      expect.objectContaining(rejection),
    )
    expect(vault_content_hash(absent)).toBe(emptyHash)
    expect(vault_content_hash(' \n\t')).toBe(emptyHash)
  })

  test('provider metadata distinguishes absence from malformed YAML', () => {
    const provider = ProviderRowFixture.local(
      ProviderRowFixture.unscoped('local'),
    )
    const snapshot: AuthProvidersSnapshot = {
      providers: [provider],
      activeVaultStoreId: { state: 'unselected' },
    }
    using revision = NookProviderSyncRevision.untracked()
    using scope = NookManagerStoreScope.unscoped()
    const syncedAt = '2026-01-02T00:00:00.000Z'
    expect(() =>
      update_provider_sync_metadata(
        snapshot,
        provider.id,
        malformed,
        revision,
        scope,
        syncedAt,
      ),
    ).toThrow(expect.objectContaining(rejection))

    const updated = update_provider_sync_metadata(
      snapshot,
      provider.id,
      absent,
      revision,
      scope,
      syncedAt,
    )
    const checkpoint: ProviderSyncCheckpoint = {
      state: 'synced',
      version: { state: 'unknown' },
      revision: { state: 'unknown' },
      synced_at: syncedAt,
      common_content_hash: emptyHash,
    }
    expect(updated.providers[0]?.syncCheckpoint).toEqual(checkpoint)
  })
})
