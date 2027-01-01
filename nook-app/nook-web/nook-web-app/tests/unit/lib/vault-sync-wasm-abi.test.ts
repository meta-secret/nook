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
  type StorageProvider,
} from '$app-wasm'
import projection from '../../../../../nook-platform/nook-core/fixtures/nook-projection.example.yaml?raw'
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
  const provider = ProviderRowFixture.local(
    ProviderRowFixture.unscoped('local'),
  )
  const snapshot: AuthProvidersSnapshot = {
    providers: [provider],
    activeVaultStoreId: { state: 'unselected' },
  }
  const syncedAt = '2026-01-02T00:00:00.000Z'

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

  test('an encrypted projection keeps the published sync labels', () => {
    expect(compare_vault_sync(projection, projection)).toBe('unchanged')
    expect(compare_vault_sync(projection, absent)).toBe('push_local')
    expect(compare_vault_sync(absent, projection)).toBe('adopt_remote')
  })

  test('only absent snapshots have the empty digest', () => {
    expect(() => vault_content_hash(malformed)).toThrow(
      expect.objectContaining(rejection),
    )
    expect(vault_content_hash(absent)).toBe(emptyHash)
    expect(vault_content_hash(' \n\t')).toBe(emptyHash)
  })

  test('provider metadata distinguishes absence from malformed YAML', () => {
    using revision = NookProviderSyncRevision.untracked()
    using scope = NookManagerStoreScope.unscoped()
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

  test('a manager can only checkpoint its own encrypted projection', () => {
    using revision = NookProviderSyncRevision.untracked()
    using other = NookManagerStoreScope.scoped('store_AAAAAAAAAAA')
    const mismatch: NookFailure = {
      kind: 'vault',
      detail: { kind: 'vaultSync', detail: 'storeIdMismatch' },
    }
    expect(() =>
      update_provider_sync_metadata(
        snapshot,
        provider.id,
        projection,
        revision,
        other,
        syncedAt,
      ),
    ).toThrow(expect.objectContaining(NookFailureFixture.matching(mismatch)))

    using invalid = NookManagerStoreScope.scoped('invalid')
    expect(() =>
      update_provider_sync_metadata(
        snapshot,
        provider.id,
        projection,
        revision,
        invalid,
        syncedAt,
      ),
    ).toThrow(
      expect.objectContaining(NookFailureFixture.validation('storeIdInvalid')),
    )

    const storeId = 'store_SMypl8K0w9Y'
    using matching = NookManagerStoreScope.scoped(storeId)
    const updated = update_provider_sync_metadata(
      snapshot,
      provider.id,
      projection,
      revision,
      matching,
      syncedAt,
    )
    const hash = vault_content_hash(projection)
    expect(hash).toMatch(/^[0-9a-f]{64}$/)
    expect(hash).not.toBe(emptyHash)
    const expected: StorageProvider = {
      ...provider,
      storeId: { state: 'storeId', value: storeId },
      syncCheckpoint: {
        state: 'synced',
        version: { state: 'unknown' },
        revision: { state: 'unknown' },
        synced_at: syncedAt,
        common_content_hash: hash,
      },
    }
    expect(updated.providers[0]).toEqual(expected)
  })
})
