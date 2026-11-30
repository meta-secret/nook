import type { Page } from '@playwright/test'
import { parseJson, readStringProperty, requireRecord } from './guards'

interface RequiredVaultStringInput {
  page: Page
  key: string
}

interface LocalIdentityKeyringEntrySnapshot {
  identityId: string
  appId: string
  wrappedAppKey: {
    protection: string
    ciphertext?: string
  }
}

interface LocalIdentityKeyringSnapshot {
  entries: LocalIdentityKeyringEntrySnapshot[]
}

enum IdentityDirectorySelectionKind {
  Empty = 'empty',
  Selected = 'selected',
}

interface IdentityDirectorySnapshot {
  selection: {
    kind: IdentityDirectorySelectionKind
    identityId?: string
  }
}

async function readRequiredVaultString({
  page,
  key,
}: RequiredVaultStringInput): Promise<string> {
  return page.evaluate(
    (valueKey) =>
      new Promise<string>((resolve, reject) => {
        const request = indexedDB.open('nook_db')
        request.onerror = () => reject(request.error)
        request.onsuccess = () => {
          const db = request.result
          const transaction = db.transaction('vault', 'readonly')
          const store = transaction.objectStore('vault')
          const valueRequest = store.get(valueKey)
          transaction.onerror = () => reject(transaction.error)
          transaction.oncomplete = () => {
            db.close()
            if (typeof valueRequest.result !== 'string') {
              reject(new Error(`Required vault value is missing: ${valueKey}`))
              return
            }
            resolve(valueRequest.result)
          }
        }
      }),
    key,
  )
}

async function readActiveIdentityKeyringEntry(
  page: Page,
): Promise<LocalIdentityKeyringEntrySnapshot> {
  const rawDirectory = await readRequiredVaultString({
    page,
    key: 'identity_directory_v1',
  })
  const rawKeyring = await readRequiredVaultString({
    page,
    key: 'local_identity_keyring_v1',
  })
  const directoryRecord = requireRecord(
    parseJson(rawDirectory),
    'identity directory',
  )
  const selectionRecord = requireRecord(
    directoryRecord.selection,
    'identity directory selection',
  )
  const kind = readStringProperty(
    selectionRecord,
    'kind',
    'identity directory selection',
  )
  if (
    kind !== IdentityDirectorySelectionKind.Empty &&
    kind !== IdentityDirectorySelectionKind.Selected
  ) {
    throw new Error(`Unknown identity directory selection kind: ${kind}`)
  }
  const selection: IdentityDirectorySnapshot['selection'] =
    'identityId' in selectionRecord
      ? {
          kind,
          identityId: readStringProperty(
            selectionRecord,
            'identityId',
            'identity directory selection',
          ),
        }
      : { kind }
  const directory: IdentityDirectorySnapshot = { selection }

  const keyringRecord = requireRecord(parseJson(rawKeyring), 'identity keyring')
  const entriesValue = keyringRecord.entries
  if (!Array.isArray(entriesValue)) {
    throw new Error('Identity keyring entries were not an array.')
  }
  const entries: LocalIdentityKeyringEntrySnapshot[] = []
  for (const entryValue of entriesValue) {
    const entryRecord = requireRecord(entryValue, 'identity keyring entry')
    const wrappedRecord = requireRecord(
      entryRecord.wrappedAppKey,
      'identity keyring wrapped app key',
    )
    const protection = readStringProperty(
      wrappedRecord,
      'protection',
      'identity keyring wrapped app key',
    )
    const wrappedAppKey =
      'ciphertext' in wrappedRecord
        ? {
            protection,
            ciphertext: readStringProperty(
              wrappedRecord,
              'ciphertext',
              'identity keyring wrapped app key',
            ),
          }
        : { protection }
    entries.push({
      identityId: readStringProperty(
        entryRecord,
        'identityId',
        'identity keyring entry',
      ),
      appId: readStringProperty(entryRecord, 'appId', 'identity keyring entry'),
      wrappedAppKey,
    })
  }
  const keyring: LocalIdentityKeyringSnapshot = { entries }
  const selectedIdentityId = directory.selection.identityId
  const entry = keyring.entries.find(
    (candidate) => candidate.identityId === selectedIdentityId,
  )
  if (!entry) {
    throw new Error(
      `Selected local identity keyring entry is missing: ${((...[v = directory.selection.kind]) => v)(selectedIdentityId)}`,
    )
  }
  return entry
}

export async function readPersistedDeviceIdentity(page: Page): Promise<string> {
  const entry = await readActiveIdentityKeyringEntry(page)
  return JSON.stringify(entry.wrappedAppKey)
}

export async function readDeviceId(page: Page): Promise<string> {
  const entry = await readActiveIdentityKeyringEntry(page)
  return entry.appId
}
