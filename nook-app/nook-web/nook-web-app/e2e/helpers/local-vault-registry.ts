import {
  activeVaultDatabase,
  type VaultDatabase,
} from './active-vault-database'
import { ok } from 'node:assert/strict'
import type { Page } from '@playwright/test'
import { readStringProperty, requireRecord } from './guards'

/** One vault in this browser's local vault list, as IndexedDB stores it. */
export type LocalVaultRegistryEntry = {
  store_id: string
  label: string
}

/** Read this browser's local vault list straight from IndexedDB. */
export async function listLocalVaultEntries(
  page: Page,
): Promise<LocalVaultRegistryEntry[]> {
  return listVaultEntriesInDatabase(page, await activeVaultDatabase(page))
}

/** Inspect the same database across navigation before the next app mounts. */
export async function listVaultEntriesInDatabase(
  page: Page,
  database: VaultDatabase,
): Promise<LocalVaultRegistryEntry[]> {
  const vaults = await page.evaluate(async (databaseName) => {
    // Reading before a device joins must not create a vault database.
    const databases = await indexedDB.databases()
    if (!databases.some((entry) => entry.name === databaseName)) return []
    return new Promise<unknown[]>((resolve, reject) => {
      const request = indexedDB.open(databaseName)
      request.onerror = () =>
        reject(((v) => (v ? v : new Error('idb open failed')))(request.error))
      request.onsuccess = () => {
        const db = request.result
        const tx = db.transaction('vault', 'readonly')
        const store = tx.objectStore('vault')
        const getReq = store.get('vault_registry')
        getReq.onerror = () =>
          reject(((v) => (v ? v : new Error('idb read failed')))(getReq.error))
        getReq.onsuccess = () => {
          try {
            const raw: unknown = getReq.result
            const parsed: unknown =
              typeof raw === 'string' ? JSON.parse(raw) : {}
            if (typeof parsed !== 'object' || Object(parsed) !== parsed) {
              resolve([])
              return
            }
            const vaultsValue: unknown = Object.getOwnPropertyDescriptor(
              parsed,
              'vaults',
            )?.value
            if (!Array.isArray(vaultsValue)) {
              resolve([])
              return
            }
            resolve(vaultsValue)
          } catch (error) {
            reject(error)
          }
        }
        tx.oncomplete = () => db.close()
      }
    })
  }, database)
  return vaults.map((value) => {
    const row = requireRecord(value, 'vault entry')
    const store_id = readStringProperty(row, 'store_id', 'vault entry')
    const label = readStringProperty(row, 'label', 'vault entry')
    ok(store_id.trim() && label.trim(), 'Expected a vault ID and label')
    return { store_id, label }
  })
}
