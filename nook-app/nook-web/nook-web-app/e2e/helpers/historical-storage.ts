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
  await writeHistoricalRow(page, row)
  await page.goto(destination)
}

export async function writeHistoricalRow(page: Page, row: HistoricalRow) {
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
}

/** Check the original database for the upgraded generation locator. */
export function countCommittedGenerationLocators(page: Page): Promise<number> {
  return page.evaluate(
    () =>
      new Promise<number>((resolve, reject) => {
        const request = indexedDB.open('nook_db', 2)
        request.onerror = () =>
          reject(new Error('Cannot read baseline database'))
        request.onsuccess = () => {
          const db = request.result
          const tx = db.transaction('projections', 'readonly')
          const count = tx
            .objectStore('projections')
            .count('simple_generation_2_committed_image_sha256')
          tx.oncomplete = () => {
            db.close()
            resolve(count.result)
          }
          tx.onabort = () => {
            db.close()
            reject(new Error('Cannot inspect baseline projections'))
          }
        }
      }),
  )
}

/** Read the original row directly after migration. */
export function readHistoricalRow(
  page: Page,
  row: HistoricalRow,
): Promise<string> {
  return page.evaluate(
    (input) =>
      new Promise<string>((resolve, reject) => {
        const request = indexedDB.open('nook_db', 2)
        request.onerror = () =>
          reject(new Error('Cannot reopen historical database'))
        request.onsuccess = () => {
          const db = request.result
          const tx = db.transaction(input.store, 'readonly')
          const loaded = tx.objectStore(input.store).get(input.key)
          loaded.onsuccess = () => resolve(String(loaded.result))
          tx.onabort = () => {
            db.close()
            reject(new Error('Cannot read historical row'))
          }
          tx.oncomplete = () => db.close()
        }
      }),
    row,
  )
}
