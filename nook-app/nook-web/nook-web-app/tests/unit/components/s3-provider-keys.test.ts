import { browserDataLifecycle } from '$lib/runtime/browser-data'
import { fireEvent, render, waitFor } from '@testing-library/svelte'
import {
  NookVaultManager,
  NookProviderSyncRevision,
  vault_content_hash,
  type AuthProvidersSnapshot,
  type ProviderSyncCheckpoint,
} from '$app-wasm'
import type { ComponentProps } from 'svelte'
import { afterEach, describe, expect, test, vi } from 'vitest'
import type { S3Connection } from '$app-wasm'
import type { StorageProvider } from '$lib/auth/providers'
import type { ProviderSyncMetadataRequest } from '$lib/vault/action-contexts'
import projection from '../../../../../nook-platform/nook-core/fixtures/nook-projection.example.yaml?raw'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import S3ProviderKeys from '../../../../nook-web-shared/src/vault-app/lib/components/S3ProviderKeys.svelte'
import {
  S3KeyFormRequests,
  type S3KeyFormRequest,
} from '../../../../nook-web-shared/src/vault-app/lib/vault/s3-key-form-request'
import { ProviderRowFixture } from '../provider-fixtures'
import { requireInputElement } from '../test-dom-helpers'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

afterEach(() => vi.restoreAllMocks())

type PanelProps = ComponentProps<typeof S3ProviderKeys>

const SPARE_SECRET = 'TEST-ONLY-device-b-secret-not-real'

/** The keys panel of one saved S3 row, saving through a spied provider
 * save, with translation keys as its text. */
class KeysFixture {
  readonly vault = VaultStateTestFixture.create()
  readonly saved: StorageProvider[] = []
  readonly manager = new NookVaultManager()
  stored: AuthProvidersSnapshot

  constructor(readonly row: StorageProvider) {
    vi.spyOn(this.vault, 't').mockImplementation((request) =>
      typeof request === 'string' ? request : request.key,
    )
    this.vault.providers = [row]
    this.stored = {
      providers: [row],
      activeVaultStoreId: { state: 'unselected' },
    }
    const manager = this.manager
    this.vault.openManager(manager)
    vi.spyOn(
      browserDataLifecycle,
      'runWithLocalDataStorageLock',
    ).mockImplementation(async (request) => request.operation())
    vi.spyOn(manager, 'load_auth_providers_snapshot').mockImplementation(
      async () => this.stored,
    )
    vi.spyOn(manager, 'save_auth_providers_snapshot').mockImplementation(
      async (snapshot) => {
        this.stored = snapshot
        this.saved.push(...snapshot.providers)
      },
    )
  }

  static s3(): KeysFixture {
    return new KeysFixture(
      ProviderRowFixture.s3(ProviderRowFixture.unscoped('s3-row')),
    )
  }

  metadataRequest(
    revision: NookProviderSyncRevision,
  ): ProviderSyncMetadataRequest {
    return { providerId: this.row.id, yaml: projection, revision }
  }

  connection(row: StorageProvider): S3Connection {
    const stored = row.provider
    switch (stored.type) {
      case 's3':
        return stored
      case 'local':
      case 'local-folder':
      case 'github':
      case 'oauth-file':
        throw new Error('the fixture row is S3')
    }
  }

  render() {
    const props: PanelProps = {
      vault: this.vault,
      provider: this.row,
      connection: this.connection(this.row),
      disabled: false,
    }
    return render(S3ProviderKeys, props)
  }
}

describe('S3 provider keys', () => {
  test('Add key saves a validated spare key on the row, sealed by the provider save', async () => {
    const fixture = KeysFixture.s3()
    const view = fixture.render()
    expect(view.getByTestId('s3-key-in-use').textContent?.trim()).toBe(
      I18N_KEYS.AuthStorageS3KeyInUse,
    )
    expect(view.queryAllByTestId('s3-add-key-form')).toHaveLength(0)

    await fireEvent.click(view.getByTestId('s3-add-key-btn'))
    // A blank key names each wrong field and saves nothing.
    await fireEvent.click(view.getByTestId('s3-add-key-save'))
    expect(
      (
        await view.findByTestId('s3-add-key-access-key-id-error')
      ).textContent?.trim(),
    ).toBe(I18N_KEYS.ErrorsValidationS3AccessKeyIdRequired)
    expect(fixture.saved).toHaveLength(0)

    const secret = view.getByTestId('s3-add-key-secret-access-key-input')
    expect(secret.getAttribute('type')).toBe('password')
    expect(secret.hasAttribute('name')).toBe(false)
    await fireEvent.input(view.getByTestId('s3-add-key-access-key-id-input'), {
      target: { value: ' device-b ' },
    })
    await fireEvent.input(secret, { target: { value: SPARE_SECRET } })
    await fireEvent.click(view.getByTestId('s3-add-key-save'))

    await waitFor(() => expect(fixture.saved).toHaveLength(1))
    const [savedRow] = fixture.saved
    if (!savedRow) throw new Error('the row is saved')
    const spares = fixture.connection(savedRow).spareKeys
    expect(spares.map((spare) => spare.accessKeyId)).toEqual(['device-b'])
    expect(fixture.connection(savedRow).accessKeyId).toBe('device-a')
    await waitFor(() =>
      expect(view.queryAllByTestId('s3-add-key-form')).toHaveLength(0),
    )
  })

  test('a key the row saves already is refused', async () => {
    const fixture = KeysFixture.s3()
    const view = fixture.render()
    await fireEvent.click(view.getByTestId('s3-add-key-btn'))
    await fireEvent.input(view.getByTestId('s3-add-key-access-key-id-input'), {
      target: { value: 'device-a' },
    })
    await fireEvent.input(
      view.getByTestId('s3-add-key-secret-access-key-input'),
      { target: { value: SPARE_SECRET } },
    )
    await fireEvent.click(view.getByTestId('s3-add-key-save'))
    expect(
      (
        await view.findByTestId('s3-add-key-access-key-id-error')
      ).textContent?.trim(),
    ).toBe(I18N_KEYS.ErrorsValidationS3AccessKeyIdDuplicate)
    expect(fixture.saved).toHaveLength(0)
    const secret = requireInputElement(
      view.getByTestId('s3-add-key-secret-access-key-input'),
    )
    expect(secret.value.length).toBe(0)
    expect(view.getByDisplayValue('device-a')).toBe(
      view.getByTestId('s3-add-key-access-key-id-input'),
    )
  })

  test('remove drops only that spare key; the key in use has no remove control', async () => {
    const base = KeysFixture.s3()
    const stored = base.connection(base.row)
    const withSpares: StorageProvider = {
      ...base.row,
      provider: {
        ...stored,
        type: 's3',
        spareKeys: [
          { accessKeyId: 'device-b', secretAccessKey: SPARE_SECRET },
          { accessKeyId: 'device-c', secretAccessKey: 'TEST-ONLY-device-c' },
        ],
      },
    }
    const fixture = new KeysFixture(withSpares)
    const view = fixture.render()
    expect(view.getAllByTestId('s3-key-row')).toHaveLength(3)
    expect(view.queryAllByTestId('s3-remove-key-device-a')).toHaveLength(0)

    await fireEvent.click(view.getByTestId('s3-remove-key-device-b'))

    await waitFor(() => expect(fixture.saved).toHaveLength(1))
    const [savedRow] = fixture.saved
    if (!savedRow) throw new Error('the row is saved')
    expect(
      fixture.connection(savedRow).spareKeys.map((spare) => spare.accessKeyId),
    ).toEqual(['device-c'])
  })

  test('the invite page opens the Add key form of its provider once', () => {
    const fixture = KeysFixture.s3()
    const asked: S3KeyFormRequest = S3KeyFormRequests.open('s3-row')
    fixture.vault.s3KeyFormRequest = asked
    const view = fixture.render()
    expect(view.getAllByTestId('s3-add-key-form')).toHaveLength(1)
    expect(fixture.vault.s3KeyFormRequest).toEqual(S3KeyFormRequests.CLOSED)
  })
})

test('a metadata update and a simultaneous spare-key edit each start from the last committed provider snapshot', async () => {
  const fixture = KeysFixture.s3()
  const view = fixture.render()
  const vault = fixture.vault
  const elsewhere = ProviderRowFixture.github(
    ProviderRowFixture.unscoped('elsewhere'),
  )
  fixture.stored = { ...fixture.stored, providers: [fixture.row, elsewhere] }
  await fireEvent.click(view.getByTestId('s3-add-key-btn'))
  await fireEvent.input(view.getByTestId('s3-add-key-access-key-id-input'), {
    target: { value: 'device-b' },
  })
  await fireEvent.input(
    view.getByTestId('s3-add-key-secret-access-key-input'),
    { target: { value: SPARE_SECRET } },
  )
  const sync = vault.updateProviderSyncMetadata(
    fixture.metadataRequest(NookProviderSyncRevision.tracked('revision-one')),
  )
  await fireEvent.click(view.getByTestId('s3-add-key-save'))
  expect((await sync).isOk()).toBe(true)
  await waitFor(() => expect(view.queryByTestId('s3-add-key-form')).toBeFalsy())
  const [first] = fixture.stored.providers
  if (!first) throw Error('Missing stored provider')
  const firstCheckpoint: Partial<ProviderSyncCheckpoint> = {
    state: 'synced',
    revision: { state: 'revision', revision: 'revision-one' },
    common_content_hash: vault_content_hash(projection),
  }
  expect(first.syncCheckpoint).toMatchObject(firstCheckpoint)
  expect(
    fixture.connection(first).spareKeys.map((key) => key.accessKeyId),
  ).toEqual(['device-b'])
  expect(fixture.stored.providers.map((row) => row.id)).toEqual([
    fixture.row.id,
    elsewhere.id,
  ])
  vault.providers = [fixture.row]
  const next = await vault.updateProviderSyncMetadata(
    fixture.metadataRequest(NookProviderSyncRevision.tracked('revision-two')),
  )
  expect(next.isOk()).toBe(true)
  const [latest] = vault.providers
  if (!latest) throw Error('Missing provider after sync')
  const latestCheckpoint: Partial<ProviderSyncCheckpoint> = {
    ...firstCheckpoint,
    revision: { state: 'revision', revision: 'revision-two' },
  }
  expect(latest.syncCheckpoint).toMatchObject(latestCheckpoint)
  expect(
    fixture.connection(latest).spareKeys.map((key) => key.accessKeyId),
  ).toEqual(['device-b'])
  expect(vault.providers).toEqual(fixture.stored.providers)
  expect(fixture.stored.providers.map((row) => row.id)).toEqual([
    fixture.row.id,
    elsewhere.id,
  ])
})

test('a stale S3 form cannot restore a removed provider', async () => {
  const fixture = KeysFixture.s3()
  const view = fixture.render()
  fixture.stored = { ...fixture.stored, providers: [] }
  await fireEvent.click(view.getByTestId('s3-add-key-btn'))
  await fireEvent.input(view.getByTestId('s3-add-key-access-key-id-input'), {
    target: { value: 'device-b' },
  })
  await fireEvent.input(
    view.getByTestId('s3-add-key-secret-access-key-input'),
    { target: { value: SPARE_SECRET } },
  )
  await fireEvent.click(view.getByTestId('s3-add-key-save'))
  await waitFor(() =>
    expect(view.getByRole('alert').textContent).toContain(
      I18N_KEYS.ErrorsVaultSelectionFailed,
    ),
  )
  expect(fixture.saved).toHaveLength(0)
  expect(fixture.stored.providers).toHaveLength(0)
  const secret = requireInputElement(
    view.getByTestId('s3-add-key-secret-access-key-input'),
  )
  expect(secret.value.length).toBe(0)
  expect(view.getByDisplayValue('device-b')).toBe(
    view.getByTestId('s3-add-key-access-key-id-input'),
  )
})

test('a vault switch during the snapshot read discards pending sync metadata', async () => {
  const fixture = KeysFixture.s3()
  let release: (snapshot: AuthProvidersSnapshot) => void = () => {}
  const pending = new Promise<AuthProvidersSnapshot>((resolve) => {
    release = resolve
  })
  vi.spyOn(fixture.manager, 'load_auth_providers_snapshot').mockReturnValueOnce(
    pending,
  )
  const update = fixture.vault.updateProviderSyncMetadata(
    fixture.metadataRequest(NookProviderSyncRevision.untracked()),
  )
  await vi.waitFor(() =>
    expect(fixture.manager.load_auth_providers_snapshot).toHaveBeenCalledOnce(),
  )
  fixture.vault.openActiveVault('different-store')
  release(fixture.stored)
  expect((await update).isErr()).toBe(true)
  expect(fixture.saved).toHaveLength(0)
  expect(fixture.vault.providers[0]?.syncCheckpoint.state).toBe('neverSynced')
})
