import { companionWasmReady } from './companion-wasm-ready'
import {
  classify_extension_persistence_databases,
  ExtensionPersistenceArea,
  ExtensionPersistenceDatabaseState,
  type ExtensionPersistenceObservation,
  extension_persistence_database_name,
  extension_persistence_store_names,
  extension_pairing_setup_storage_key,
  matching_extension_persistence_stores,
} from '../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'

type ExtensionPageFunctionWithoutArgument<Result> = () =>
  Result | Promise<Result>
type ExtensionExecutionScope = {
  evaluate<Result>(
    pageFunction: ExtensionPageFunctionWithoutArgument<Result>,
  ): Promise<Result>
  evaluate<Argument, Result>(
    pageFunction: ExtensionPageFunctionWithArgument<Argument, Result>,
    argument: Argument,
  ): Promise<Result>
}

async function evaluateExtensionScopeWithoutArgument<Result>([
  scope,
  pageFunction,
]: readonly [
  ExtensionExecutionScope,
  ExtensionPageFunctionWithoutArgument<Result>,
]): Promise<Result> {
  return scope.evaluate(pageFunction)
}

type ExtensionPageFunctionWithArgument<Argument, Result> = (
  argument: Argument,
) => Result | Promise<Result>

async function evaluateExtensionScopeWithArgument<Argument, Result>([
  scope,
  pageFunction,
  argument,
]: readonly [
  ExtensionExecutionScope,
  ExtensionPageFunctionWithArgument<Argument, Result>,
  Argument,
]): Promise<Result> {
  return scope.evaluate(pageFunction, argument)
}

export type ExtensionPersistenceSnapshot = {
  pairingState: string
  eventLogState: string
  providerState: string
}

type IndexedDbSnapshotArgs = {
  scope: ExtensionExecutionScope
  area: ExtensionPersistenceArea
}

type IndexedDbReadArgs = {
  databaseName: string
  storeNames: string[]
}

async function observedDatabaseNames(
  scope: ExtensionExecutionScope,
): Promise<string[]> {
  return evaluateExtensionScopeWithoutArgument([
    scope,
    async () => {
      const names: string[] = []
      for (const database of await indexedDB.databases()) {
        if (typeof database.name === 'string') names.push(database.name)
      }
      return names
    },
  ])
}

async function observedStoreNames(
  args: IndexedDbSnapshotArgs,
): Promise<string[]> {
  const databaseName = extension_persistence_database_name(args.area)
  const readStoreNames = async (name: string) => {
    const database = await new Promise<IDBDatabase>((resolve, reject) => {
      const request = indexedDB.open(name)
      request.onsuccess = () => resolve(request.result)
      request.onerror = () => reject(request.error)
    })
    try {
      return Array.from(database.objectStoreNames)
    } finally {
      database.close()
    }
  }
  return evaluateExtensionScopeWithArgument([
    args.scope,
    readStoreNames,
    databaseName,
  ])
}

async function readDatabaseSnapshot(
  args: IndexedDbSnapshotArgs,
): Promise<string> {
  await companionWasmReady
  const databaseNames = await observedDatabaseNames(args.scope)
  const databaseObservation: ExtensionPersistenceObservation = {
    area: args.area,
    observedNames: databaseNames,
  }
  const databaseState =
    classify_extension_persistence_databases(databaseObservation)
  if (databaseState === ExtensionPersistenceDatabaseState.Absent) {
    return 'database:absent'
  }

  const stores = await observedStoreNames(args)
  const storeObservation: ExtensionPersistenceObservation = {
    area: args.area,
    observedNames: stores,
  }
  const storeNames = matching_extension_persistence_stores(storeObservation)
  if (storeNames.length === 0) return 'stores:absent'

  const readArgs: IndexedDbReadArgs = {
    databaseName: extension_persistence_database_name(args.area),
    storeNames,
  }
  const readSnapshot = async (input: IndexedDbReadArgs) => {
    const database = await new Promise<IDBDatabase>((resolve, reject) => {
      const request = indexedDB.open(input.databaseName)
      request.onsuccess = () => resolve(request.result)
      request.onerror = () => reject(request.error)
    })
    try {
      const transaction = database.transaction(input.storeNames, 'readonly')
      const snapshots = await Promise.all(
        input.storeNames.map(async (storeName) => {
          const store = transaction.objectStore(storeName)
          const keys = await new Promise<IDBValidKey[]>((resolve, reject) => {
            const request = store.getAllKeys()
            request.onsuccess = () => resolve(request.result)
            request.onerror = () => reject(request.error)
          })
          const values = await new Promise<unknown[]>((resolve, reject) => {
            const request = store.getAll()
            request.onsuccess = () => resolve(request.result)
            request.onerror = () => reject(request.error)
          })
          return { storeName, keys, values }
        }),
      )
      return JSON.stringify(snapshots)
    } finally {
      database.close()
    }
  }
  return evaluateExtensionScopeWithArgument([
    args.scope,
    readSnapshot,
    readArgs,
  ])
}

export async function readExtensionPersistenceSnapshot(
  scope: ExtensionExecutionScope,
): Promise<ExtensionPersistenceSnapshot> {
  const pairingArgs: IndexedDbSnapshotArgs = {
    scope,
    area: ExtensionPersistenceArea.Pairing,
  }
  const eventLogArgs: IndexedDbSnapshotArgs = {
    scope,
    area: ExtensionPersistenceArea.EventLog,
  }
  const providerArgs: IndexedDbSnapshotArgs = {
    scope,
    area: ExtensionPersistenceArea.Provider,
  }
  const [pairingState, eventLogState, providerState] = await Promise.all([
    readDatabaseSnapshot(pairingArgs),
    readDatabaseSnapshot(eventLogArgs),
    readDatabaseSnapshot(providerArgs),
  ])
  return { pairingState, eventLogState, providerState }
}

/** Read only the ready receipt for the named vault. No other pairing data
 * leaves the extension origin, and an absent database is never initialized. */
export async function hasPairingReceipt({
  worker,
  vaultName,
}: {
  readonly worker: ExtensionExecutionScope
  readonly vaultName: string
}) {
  await companionWasmReady
  const area = ExtensionPersistenceArea.Pairing
  const [storeName] = extension_persistence_store_names(area)
  if (!storeName) throw new Error('Missing companion pairing store')
  const key = {
    databaseName: extension_persistence_database_name(area),
    storeName,
    setupKey: extension_pairing_setup_storage_key(),
    vaultName,
  }
  return worker.evaluate(
    async ({ databaseName, storeName, setupKey, vaultName }) => {
      const databases = await indexedDB.databases()
      if (!databases.some((database) => database.name === databaseName))
        return false
      const database = await new Promise<IDBDatabase>((resolve, reject) => {
        const request = indexedDB.open(databaseName)
        request.onupgradeneeded = () => request.transaction?.abort()
        request.onsuccess = () => resolve(request.result)
        request.onerror = () => reject(request.error)
      })
      try {
        if (!database.objectStoreNames.contains(storeName)) return false
        const store = database
          .transaction(storeName, 'readonly')
          .objectStore(storeName)
        return await new Promise<boolean>((resolve, reject) => {
          const request = store.get(setupKey)
          request.onsuccess = () => {
            const record: unknown = request.result
            resolve(
              typeof record === 'object' &&
                !!record &&
                'status' in record &&
                record.status === 'ready' &&
                'selectedVaultName' in record &&
                record.selectedVaultName === vaultName &&
                'selectedVaultStoreId' in record &&
                typeof record.selectedVaultStoreId === 'string' &&
                record.selectedVaultStoreId.length > 0 &&
                'eventCount' in record &&
                typeof record.eventCount === 'number',
            )
          }
          request.onerror = () => reject(request.error)
        })
      } finally {
        database.close()
      }
    },
    key,
  )
}

export async function readExtensionPairingStorage(
  scope: ExtensionExecutionScope,
): Promise<Record<string, unknown>> {
  // Opening a database the extension has not created yet would create an
  // empty one and keep the extension from adding its stores; companion Rust
  // decides whether the pairing database and store exist.
  await companionWasmReady
  const databaseObservation: ExtensionPersistenceObservation = {
    area: ExtensionPersistenceArea.Pairing,
    observedNames: await observedDatabaseNames(scope),
  }
  if (
    classify_extension_persistence_databases(databaseObservation) ===
    ExtensionPersistenceDatabaseState.Absent
  ) {
    return {}
  }
  const storeArgs: IndexedDbSnapshotArgs = {
    scope,
    area: ExtensionPersistenceArea.Pairing,
  }
  const storeObservation: ExtensionPersistenceObservation = {
    area: ExtensionPersistenceArea.Pairing,
    observedNames: await observedStoreNames(storeArgs),
  }
  if (matching_extension_persistence_stores(storeObservation).length === 0) {
    return {}
  }
  return evaluateExtensionScopeWithoutArgument([
    scope,
    async () => {
      const database = await new Promise<IDBDatabase>((resolve, reject) => {
        const request = indexedDB.open('nook_extension', 1)
        request.onsuccess = () => resolve(request.result)
        request.onerror = () => reject(request.error)
      })
      try {
        const transaction = database.transaction('pairing', 'readonly')
        const store = transaction.objectStore('pairing')
        const keys = await new Promise<IDBValidKey[]>((resolve, reject) => {
          const request = store.getAllKeys()
          request.onsuccess = () => resolve(request.result)
          request.onerror = () => reject(request.error)
        })
        const values = await new Promise<unknown[]>((resolve, reject) => {
          const request = store.getAll()
          request.onsuccess = () => resolve(request.result)
          request.onerror = () => reject(request.error)
        })
        return Object.fromEntries(
          keys.map((key, index) => [String(key), values[index]]),
        )
      } finally {
        database.close()
      }
    },
  ])
}

export async function writeExtensionPairingStorage(
  scope: ExtensionExecutionScope,
  entries: Record<string, unknown>,
): Promise<void> {
  const writeStorage = async (storageEntries: Record<string, unknown>) => {
    const database = await new Promise<IDBDatabase>((resolve, reject) => {
      const request = indexedDB.open('nook_extension', 1)
      request.onupgradeneeded = () => {
        request.result.createObjectStore('pairing')
      }
      request.onsuccess = () => resolve(request.result)
      request.onerror = () => reject(request.error)
    })
    try {
      const transaction = database.transaction('pairing', 'readwrite')
      const store = transaction.objectStore('pairing')
      for (const [key, value] of Object.entries(storageEntries)) {
        store.put(value, key)
      }
      await new Promise<void>((resolve, reject) => {
        transaction.oncomplete = () => resolve()
        transaction.onerror = () => reject(transaction.error)
      })
    } finally {
      database.close()
    }
  }
  await evaluateExtensionScopeWithArgument([scope, writeStorage, entries])
}
