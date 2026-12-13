import type { Page } from '@playwright/test'

export enum HistoricalStore {
  Vault = 'vault',
  Outbox = 'outbox',
  Events = 'events',
}

export type HistoricalRow = {
  readonly store: HistoricalStore
  readonly key: string
  readonly value: string
}

/** Install a row at the original release's schema before any application JS runs. */
export async function openHistoricalStorage(
  page: Page,
  row: HistoricalRow,
  destination = '/',
) {
  await page.route('**/migration-fixture', (route) =>
    route.fulfill({ contentType: 'text/html', body: '<!doctype html>' }),
  )
  await page.route('**/releases/index.json', (route) =>
    route.fulfill({ contentType: 'application/json', body: '{"releases":[]}' }),
  )
  await page.goto('/migration-fixture')
  await page.evaluate(
    (input) =>
      new Promise<void>((resolve, reject) => {
        const request = indexedDB.open('nook_db', 2)
        request.onupgradeneeded = () => {
          for (const name of [
            'vault',
            'events',
            'projections',
            'provider_receipts',
            'outbox',
          ]) {
            request.result.createObjectStore(name)
          }
        }
        request.onerror = () =>
          reject(new Error('Cannot create historical database'))
        request.onsuccess = () => {
          const db = request.result
          const tx = db.transaction(input.store, 'readwrite')
          tx.onabort = () => {
            db.close()
            reject(new Error('Cannot install historical row'))
          }
          tx.oncomplete = () => {
            db.close()
            resolve()
          }
          tx.objectStore(input.store).put(input.value, input.key)
        }
      }),
    row,
  )
  await page.goto(destination)
}
