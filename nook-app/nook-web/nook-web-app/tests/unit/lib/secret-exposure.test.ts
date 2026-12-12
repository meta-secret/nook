import { ok, err } from 'neverthrow'
import {
  NativeVaultStorageFailure,
  VaultStorageFailure,
  VaultStorageFailureKind,
} from '$lib/runtime/storage-failure'
import { describe, expect, test, vi } from 'vitest'
import { SecretType, type NookSecretRecord } from '$lib/nook'
import type { PersonalDataView } from '$app-wasm'
import { SecretExposure } from '$lib/vault/secret-exposure'
import type { Result } from 'neverthrow'
import {
  VaultOperationStale,
  VaultOperationStaleKind,
} from '$lib/runtime/vault-operation-stale'

function fakeRecord(value: string) {
  return {
    account: '',
    algorithm: '',
    backupCodes: [],
    cardNumber: '',
    cardholderName: '',
    contentBase64: '',
    cvv: '',
    digits: 0,
    displayTitle: '',
    expirationMonth: '',
    expirationYear: '',
    expiresAt: '',
    fileName: '',
    groupKey: '',
    id: 'secret-fixture',
    issuer: '',
    key: '',
    last4: '',
    mimeType: '',
    name: '',
    note: '',
    notes: '',
    passkeyUserDisplayName: '',
    passkeyUserName: '',
    password: '',
    period: 0,
    get personalData(): PersonalDataView {
      throw new Error('Only personal-data records have a personal-data view.')
    },
    primaryCredential: value,
    rpId: '',
    seed: '',
    sizeBytes: 0,
    summary: '',
    title: '',
    totpSecret: '',
    type: SecretType.Login,
    username: '',
    websiteUrl: '',
    matches_search: vi.fn(() => false),
    free: vi.fn(),
    [Symbol.dispose]: vi.fn(),
  } satisfies NookSecretRecord
}

function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>((admit) => {
    resolve = admit
  })
  return { promise, resolve }
}

describe('secret exposure lifecycle', () => {
  test('does not decrypt until reveal is requested', async () => {
    const load = vi.fn(async () => ok(fakeRecord('credential')))
    expect(load).not.toHaveBeenCalled()

    const records = await new SecretExposure({}).toggle({
      id: 'secret-1',
      load: load,
    })

    expect(load).toHaveBeenCalledOnce()
    expect(records.isOk()).toBe(true)
    if (records.isErr()) return
    expect(records.value).not.toBeInstanceOf(VaultOperationStale)
    if (records.value instanceof VaultOperationStale)
      throw new Error('Reveal unexpectedly returned a stale outcome')
    expect(records.value['secret-1']?.primaryCredential).toBe('credential')
  })

  test('hiding a revealed secret frees and removes plaintext', async () => {
    const record = fakeRecord('credential')
    const records = await new SecretExposure({ 'secret-1': record }).toggle({
      id: 'secret-1',
      load: vi.fn(),
    })

    expect(record.free).toHaveBeenCalledOnce()
    expect(
      records.isOk() ? Object.hasOwn(records.value, 'secret-1') : records.error,
    ).toBe(false)
  })

  test('copy decrypts a hidden record for one action then frees it', async () => {
    const record = fakeRecord('credential')
    const copied = vi.fn()

    await new SecretExposure({}).withRecord({
      id: 'secret-1',
      load: async () => ok(record),
      action: (secret) => {
        copied(secret.primaryCredential)
        return ok()
      },
    })

    expect(copied).toHaveBeenCalledWith('credential')
    expect(record.free).toHaveBeenCalledOnce()
  })

  test('transient copy never reuses a revealed presentation record', async () => {
    const revealed = fakeRecord('revealed credential')
    const transient = fakeRecord('transient credential')
    const copied = vi.fn()

    await new SecretExposure({ 'secret-1': revealed }).withTransientRecord({
      id: 'secret-1',
      load: async () => ok(transient),
      action: (secret) => {
        copied(secret.primaryCredential)
        return ok()
      },
    })

    expect(copied).toHaveBeenCalledWith('transient credential')
    expect(transient.free).toHaveBeenCalledOnce()
    expect(revealed.free).not.toHaveBeenCalled()
  })

  test('copy reuses an already revealed record without freeing it', async () => {
    const record = fakeRecord('credential')
    const load = vi.fn()

    await new SecretExposure({ 'secret-1': record }).withRecord({
      id: 'secret-1',
      load: load,
      action: () => ok(),
    })

    expect(load).not.toHaveBeenCalled()
    expect(record.free).not.toHaveBeenCalled()
  })

  test('failed hidden-record actions still free plaintext', async () => {
    const record = fakeRecord('credential')

    const copied = await new SecretExposure({}).withRecord({
      id: 'secret-1',
      load: async () => ok(record),
      action: () =>
        err(new NativeVaultStorageFailure(new Error('provider unavailable'))),
    })
    expect(copied.isErr()).toBe(true)
    expect(record.free).toHaveBeenCalledOnce()
  })

  test('page replacement frees every revealed record', () => {
    const first = fakeRecord('first')
    const second = fakeRecord('second')

    new SecretExposure({ first, second }).free()

    expect(first.free).toHaveBeenCalledOnce()
    expect(second.free).toHaveBeenCalledOnce()
  })

  test('a record loaded after release is freed without being exposed', async () => {
    const record = fakeRecord('late credential')
    const pending = deferred<Result<NookSecretRecord, VaultStorageFailure>>()
    const exposure = new SecretExposure({})
    const toggled = exposure.toggle({
      id: 'secret-1',
      load: () => pending.promise,
    })

    exposure.free()
    pending.resolve(ok(record))
    const result = await toggled

    expect(result.isOk()).toBe(true)
    if (result.isOk()) {
      expect(result.value).toBeInstanceOf(VaultOperationStale)
      if (result.value instanceof VaultOperationStale)
        expect(result.value.kind).toBe(VaultOperationStaleKind.OwnerReleased)
    }
    expect(record.free).toHaveBeenCalledOnce()
    const current = fakeRecord('current credential')
    const committedPage = new SecretExposure({})
    const explicitReveal = await committedPage.toggle({
      id: 'secret-1',
      load: async () => ok(current),
    })
    explicitReveal.match(
      (value) => expect(value).toEqual({ 'secret-1': current }),
      () => {
        throw new Error('Current page reveal unexpectedly failed')
      },
    )
    committedPage.free()
    expect(current.free).toHaveBeenCalledOnce()
  })

  test('does not start a reveal after its presentation owner is released', async () => {
    const load = vi.fn(async () => ok(fakeRecord('credential')))
    const exposure = new SecretExposure({})

    exposure.free()
    const result = await exposure.toggle({ id: 'secret-1', load })

    expect(result.isOk()).toBe(true)
    if (result.isOk()) expect(result.value).toBeInstanceOf(VaultOperationStale)
    expect(load).not.toHaveBeenCalled()
  })

  test('does not surface an obsolete load failure after release', async () => {
    const pending = deferred<Result<NookSecretRecord, VaultStorageFailure>>()
    const exposure = new SecretExposure({})
    const toggled = exposure.toggle({
      id: 'secret-1',
      load: () => pending.promise,
    })

    exposure.free()
    pending.resolve(
      err(new NativeVaultStorageFailure(new Error('provider unavailable'))),
    )
    const result = await toggled

    expect(result.isOk()).toBe(true)
    if (result.isOk()) {
      expect(result.value).toBeInstanceOf(VaultOperationStale)
      if (result.value instanceof VaultOperationStale)
        expect(result.value.kind).toBe(VaultOperationStaleKind.OwnerReleased)
    }
  })

  test('preserves a browser-data invalidation failure after release', async () => {
    const pending = deferred<Result<NookSecretRecord, VaultStorageFailure>>()
    const exposure = new SecretExposure({})
    const toggled = exposure.toggle({
      id: 'secret-1',
      load: () => pending.promise,
    })

    exposure.free()
    pending.resolve(
      err(new VaultStorageFailure(VaultStorageFailureKind.GenerationChanged)),
    )
    const result = await toggled

    expect(result.isErr()).toBe(true)
    if (result.isErr())
      expect(result.error.kind).toBe(VaultStorageFailureKind.GenerationChanged)
  })

  test('a duplicate concurrent load is discarded at the active boundary', async () => {
    const firstRecord = fakeRecord('first credential')
    const secondRecord = fakeRecord('second credential')
    const first = deferred<Result<NookSecretRecord, VaultStorageFailure>>()
    const second = deferred<Result<NookSecretRecord, VaultStorageFailure>>()
    const load = vi
      .fn()
      .mockImplementationOnce(() => first.promise)
      .mockImplementationOnce(() => second.promise)
    const exposure = new SecretExposure({})

    const firstToggle = exposure.toggle({ id: 'secret-1', load })
    const secondToggle = exposure.toggle({ id: 'secret-1', load })
    second.resolve(ok(secondRecord))
    await secondToggle
    first.resolve(ok(firstRecord))
    await firstToggle

    expect(firstRecord.free).toHaveBeenCalledOnce()
    expect(secondRecord.free).not.toHaveBeenCalled()
    exposure.free()
    expect(secondRecord.free).toHaveBeenCalledOnce()
  })
})
