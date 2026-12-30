import { expect, test } from 'vitest'
import { StorageObservationStatus } from '$lib/app/release-archive'
import { SimpleRecoveryFixture } from '../simple-recovery-fixture'
import {
  simple_compatibility_kinds,
  simple_keyring_schema,
  simple_release_capabilities,
  simple_release_compatibility,
  simple_startup_compatibility,
  simple_vault_format_lineage,
  type SimpleKeyringHeader,
  type SimpleLocalInventory,
} from '$app-wasm'

test('the compiled Simple reader only confirms current keyrings', () => {
  const writer = simple_keyring_schema()
  expect(writer.version).toBe('2.0.0')
  expect(writer.envelopeVersion).toBe(2)
  const capabilities = simple_release_capabilities()
  expect(capabilities.readerProfile).toBe('simple-browser-keyring-v2')

  const source = {
    tag: 'v4.0.0',
    path: '/releases/v4.0.0/',
    commit: 'a'.repeat(40),
    sourceSha256: 'ab'.repeat(32),
  }
  const release = {
    ...source,
    vaultCapabilityEvidence: source,
    vaultCapabilities: capabilities,
    vaultFormatLineage: simple_vault_format_lineage(),
  }
  const catalog = { releases: [release] }
  const catalogJson = JSON.stringify(catalog)
  const kinds = simple_compatibility_kinds()
  const headers: ReadonlyArray<{
    keyring: SimpleKeyringHeader
    storage:
      StorageObservationStatus.Observed | StorageObservationStatus.Unknown
    compatibility: typeof kinds.direct | typeof kinds.unknown
  }> = [
    {
      keyring: 'v2',
      storage: StorageObservationStatus.Observed,
      compatibility: kinds.direct,
    },
    {
      keyring: 'unknown',
      storage: StorageObservationStatus.Unknown,
      compatibility: kinds.unknown,
    },
  ]
  for (const { keyring, storage, compatibility } of headers) {
    const inventory: SimpleLocalInventory = {
      kind: 'observed',
      generations: [
        {
          format: capabilities.direct,
          state: kinds.active,
          contents: kinds.vaultAndKeyring,
          identityEvidence: 'directory',
          migration: 'noKnownBlocker',
          keyring,
        },
      ],
    }
    const report = simple_release_compatibility(catalogJson, inventory)
    const [copy] = report.groups
    expect(copy?.keyring).toBe(keyring)
    expect(copy?.keyringStorage.status).toBe(storage)
    expect(copy?.releases[0]?.status).toBe(compatibility)
    expect(copy?.guidance.migration.kind).toBe('Unavailable')
  }
})

test('a failed startup excludes the current archive from verified recovery links', () => {
  const request = SimpleRecoveryFixture.request('/releases/v4.0.0/')
  const [device] = simple_release_compatibility(
    request.catalog_text,
    request.inventory,
  ).groups
  const migration = { kind: 'Archive', release: { path: request.mount } }
  expect(device?.guidance.migration).toMatchObject(migration)
  const [startup] = simple_startup_compatibility(request).groups
  const direct = { kind: 'available', release: { path: '/releases/v5.0.0/' } }
  expect(startup?.guidance.directReader).toMatchObject(direct)
  expect(startup?.guidance.migration.kind).toBe('Unavailable')
})
