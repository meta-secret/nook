import { describe, expect, test } from 'bun:test'
import { isBitwardenImportPopup } from '../src/background/service-worker/bitwarden-import-sender'
import {
  BitwardenPopupImport,
  type BitwardenPopupInput,
} from '../src/lib/bitwarden-popup-import'
import { BitwardenImportLifetime } from '../src/offscreen/bitwarden-import-lifetime'
import {
  BITWARDEN_POPUP_IMPORT,
  BitwardenCloudOutcome,
  BitwardenCloudRegion,
  type BitwardenCloudImportMessage,
  readBitwardenSealedInput,
  readBitwardenImportResponse,
} from '../src/lib/bitwarden-import-wire'

const id = 'a'.repeat(32)
const url = (page: string): string => `chrome-extension://${id}/${page}`
const popup = url('popup/index.html?intent=bitwarden-import')
const tab: chrome.tabs.Tab = {
  id: 1,
  index: 0,
  pinned: false,
  highlighted: true,
  windowId: 1,
  active: true,
  incognito: false,
  selected: true,
  discarded: false,
  autoDiscardable: true,
  frozen: false,
  lastAccessed: 0,
  groupId: -1,
}

describe('user-initiated extension vault migration', () => {
  test('only the top-level import popup of this installation may submit', () => {
    const sender: chrome.runtime.MessageSender = {
      id,
      url: popup,
      tab,
      frameId: 0,
    }
    expect(
      isBitwardenImportPopup({
        sender,
        runtimeId: id,
        popupUrl: url('popup/index.html'),
      }),
    ).toBe(true)
    const rejected: chrome.runtime.MessageSender[] = [
      {
        ...sender,
        url: 'https://nokey.sh/popup/index.html?intent=bitwarden-import',
      },
      { ...sender, url: 'https://example.org' },
      { ...sender, url: popup.replace(id, 'b'.repeat(32)) },
      { ...sender, url: popup.replace('bitwarden-import', 'unlock') },
      { ...sender, url: popup.replace('popup/', 'content/') },
      { ...sender, frameId: 1 },
      { ...sender, id: 'other-extension' },
    ]
    for (const candidate of rejected) {
      expect(
        isBitwardenImportPopup({
          sender: candidate,
          runtimeId: id,
          popupUrl: url('popup/index.html'),
        }),
      ).toBe(false)
    }
  })
  test('only import counts cross back to the popup', () => {
    const counts = {
      kind: BitwardenCloudOutcome.Imported,
      imported: 1,
      skippedDuplicates: 0,
      skippedUnsupported: 0,
      skippedDeleted: 0,
      skippedOrganization: 0,
    }
    expect(
      readBitwardenImportResponse({
        ...counts,
        additionalField: 'private data',
      }),
    ).toEqual(counts)
    expect(readBitwardenImportResponse({ ...counts, imported: -1 })).toEqual({
      kind: BitwardenCloudOutcome.Rejected,
    })
    expect(
      readBitwardenImportResponse({ ok: false, error: 'private data' }),
    ).toEqual({ kind: BitwardenCloudOutcome.Rejected })
  })
})

test('the key shortcut opens only the selected Bitwarden web vault settings', () => {
  const dependencies: ConstructorParameters<typeof BitwardenPopupImport>[0] = {
    async seal() {
      throw new Error('unexpected seal')
    },
    async send() {
      throw new Error('unexpected send')
    },
  }
  const popup = new BitwardenPopupImport(dependencies)
  expect(popup.keysUrl(BitwardenCloudRegion.Us)).toBe(
    'https://vault.bitwarden.com/#/settings/security/security-keys',
  )
  expect(popup.keysUrl(BitwardenCloudRegion.Eu)).toBe(
    'https://vault.bitwarden.eu/#/settings/security/security-keys',
  )
})

test('multiple paired vaults require an explicit choice and seal only the chosen grant', async () => {
  const first = {
    vaultStoreId: 'store_default',
    vaultName: 'Default',
    deviceId: 'device',
    identityLabel: 'Local',
    isDefault: true,
    fillsPasswords: true,
    managesPasskeys: false,
  }
  const second = {
    ...first,
    vaultStoreId: 'store_selected',
    vaultName: 'Selected',
    isDefault: false,
  }
  const vaults = [first, second]
  const observed: string[] = []
  const dependencies: ConstructorParameters<typeof BitwardenPopupImport>[0] = {
    async seal({ input }) {
      observed.push(input.vaultStoreId)
      return 'sealed'
    },
    async send(message) {
      observed.push(message.payload.vaultStoreId)
      return { kind: BitwardenCloudOutcome.Rejected }
    },
  }
  const popup = new BitwardenPopupImport(dependencies)
  const selection = { vaults, vaultStoreId: '' }
  expect(popup.destination(selection)).toBeUndefined()
  selection.vaultStoreId = second.vaultStoreId
  const selected = popup.destination(selection)
  expect(selected).toBe(second)
  if (!selected) throw new Error('selected grant missing')
  const input: BitwardenPopupInput = {
    vaultStoreId: selected.vaultStoreId,
    region: BitwardenCloudRegion.Us,
    clientId: 'user.synthetic',
    clientSecret: 'synthetic',
    masterPassword: 'synthetic',
  }
  const request = { input, signal: new AbortController().signal }
  await popup.run(request)
  expect(observed).toEqual([second.vaultStoreId, second.vaultStoreId])
  selection.vaults = [first]
  expect(popup.destination(selection)).toBeUndefined()
  selection.vaultStoreId = ''
  expect(popup.destination(selection)).toBe(first)
  selection.vaults = vaults
  expect(popup.destination(selection)).toBeUndefined()
})

test('the popup broadcast carries only ciphertext and the selected destination', async () => {
  const input: BitwardenPopupInput = {
    region: BitwardenCloudRegion.Eu,
    vaultStoreId: 'store_abcdefghijk',
    clientId: 'user.synthetic',
    clientSecret: 'example-key',
    masterPassword: 'example-password',
  }
  const sealedInput = 'synthetic ciphertext supplied by the local sealer'
  const observed: BitwardenCloudImportMessage[] = []
  const dependencies: ConstructorParameters<typeof BitwardenPopupImport>[0] = {
    async seal({ input: fields }) {
      expect(fields).not.toHaveProperty('email')
      expect(fields.clientSecret).toBe('example-key')
      expect(fields.masterPassword).toBe('example-password')
      return sealedInput
    },
    async send(message) {
      observed.push(message)
      expect(input.clientSecret).toBe('')
      return { kind: BitwardenCloudOutcome.Rejected }
    },
  }
  await new BitwardenPopupImport(dependencies).run({
    input,
    signal: new AbortController().signal,
  })
  expect(observed).toEqual([
    {
      type: BITWARDEN_POPUP_IMPORT,
      payload: { vaultStoreId: input.vaultStoreId, sealedInput },
    },
  ])
  expect(input.masterPassword).toBe('')
})

test('failed sealing clears the form credentials and never starts transmission', async () => {
  const input: BitwardenPopupInput = {
    region: BitwardenCloudRegion.Us,
    vaultStoreId: 'store_abcdefghijk',
    clientId: 'user.synthetic',
    clientSecret: 'example-key',
    masterPassword: 'example-password',
  }
  let deliveries = 0
  const dependencies: ConstructorParameters<typeof BitwardenPopupImport>[0] = {
    async seal() {
      throw new Error('test sealer failure')
    },
    async send() {
      deliveries++
      return { kind: BitwardenCloudOutcome.Rejected }
    },
  }
  const outcome = await new BitwardenPopupImport(dependencies).run({
    input,
    signal: new AbortController().signal,
  })
  expect(outcome).toEqual({ kind: BitwardenCloudOutcome.Rejected })
  expect(deliveries).toBe(0)
  expect(input.clientId).toBe('')
  expect(input.clientSecret).toBe('')
  expect(input.masterPassword).toBe('')
})

test('an import signal cannot survive a device lock or a later unlock', () => {
  const lifetime = new BitwardenImportLifetime()
  expect(lifetime.signal.aborted).toBe(true)
  lifetime.activate()
  const pending = lifetime.signal
  expect(pending.aborted).toBe(false)
  lifetime.revoke()
  lifetime.activate()
  expect(pending.aborted).toBe(true)
  expect(lifetime.signal.aborted).toBe(false)
})

test('the worker rejects old credential-bearing popup payloads', () => {
  const sealed = {
    vaultStoreId: 'store_abcdefghijk',
    sealedInput: 'test ciphertext',
  }
  expect(readBitwardenSealedInput(sealed)).toEqual(sealed)
  expect(() =>
    readBitwardenSealedInput({ ...sealed, masterPassword: 'test password' }),
  ).toThrow()
  expect(() =>
    readBitwardenSealedInput({
      vaultStoreId: 'store_abcdefghijk',
      email: 'test@example.com',
    }),
  ).toThrow()
})

test('a lock before or during local sealing prevents any dispatch', async () => {
  const pending = Promise.withResolvers<string>()
  let attempts = 0
  let deliveries = 0
  const dependencies: ConstructorParameters<typeof BitwardenPopupImport>[0] = {
    seal() {
      attempts++
      return pending.promise
    },
    async send() {
      deliveries++
      return { kind: BitwardenCloudOutcome.Rejected }
    },
  }
  const importer = new BitwardenPopupImport(dependencies)
  const input = (): BitwardenPopupInput => ({
    region: BitwardenCloudRegion.Eu,
    vaultStoreId: 'store_abcdefghijk',
    clientId: 'user.synthetic',
    clientSecret: 'example-key',
    masterPassword: 'example-password',
  })
  const cancelled = input()
  expect(
    await importer.run({ input: cancelled, signal: AbortSignal.abort() }),
  ).toEqual({
    kind: BitwardenCloudOutcome.Rejected,
  })
  expect(cancelled.masterPassword).toBe('')
  expect(attempts).toBe(0)
  const controller = new AbortController()
  const unlocking = input()
  const result = importer.run({ input: unlocking, signal: controller.signal })
  expect(attempts).toBe(1)
  controller.abort()
  pending.resolve('synthetic ciphertext')
  expect(await result).toEqual({ kind: BitwardenCloudOutcome.Rejected })
  expect(unlocking.clientSecret).toBe('')
  expect(deliveries).toBe(0)
})

test('pairing resets rotate imports only while the device remains unlocked', () => {
  const lifetime = new BitwardenImportLifetime()
  lifetime.beginVaultReset()
  lifetime.finishVaultReset()
  expect(lifetime.signal.aborted).toBe(true)

  lifetime.activate()
  const previous = lifetime.signal
  // Both synchronous receipt and the queued handler observe the same reset.
  lifetime.beginVaultReset()
  lifetime.beginVaultReset()
  expect(previous.aborted).toBe(true)
  lifetime.finishVaultReset()
  const nextImport = lifetime.signal
  expect(nextImport.aborted).toBe(false)
  expect(previous.aborted).toBe(true)

  lifetime.beginVaultReset()
  lifetime.revoke()
  lifetime.finishVaultReset()
  expect(nextImport.aborted).toBe(true)
  expect(lifetime.signal.aborted).toBe(true)
})
