import type { Page } from '@playwright/test'
import { Effect } from 'effect'
import directory from '../../../../nook-platform/nook-core/fixtures/generation/v3.0.1-public-directory.json' with { type: 'json' }
import keyring from '../../../../nook-platform/nook-core/fixtures/generation/v3.0.1-protected-keyring.json' with { type: 'json' }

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

type HistoricalRecords = HistoricalRow | readonly HistoricalRow[]

/** The released PIN keyring and matching public directory have no vault yet. */
export class HistoricalPinDevice {
  constructor(private readonly page: Page) {}

  open(): Promise<void> {
    const records: HistoricalRow[] = [
      {
        store: HistoricalStore.Vault,
        key: 'identity_directory_v1',
        value: JSON.stringify(directory),
      },
      {
        store: HistoricalStore.Vault,
        key: 'local_identity_keyring_v1',
        value: JSON.stringify(keyring),
      },
    ]
    return openHistoricalStorage(this.page, records, '/setup')
  }

  unlock(): Promise<void> {
    const page = this.page
    return Effect.runPromise(
      Effect.gen(function* () {
        yield* Effect.promise(() =>
          page
            .getByTestId('card-pin-input')
            .fill('migration fixture test only'),
        )
        yield* Effect.promise(() => page.getByTestId('card-pin-submit').click())
      }),
    )
  }
}

/** Install related rows together before any application JS runs. */
export async function openHistoricalStorage(
  page: Page,
  records: HistoricalRecords,
  destination = '/',
) {
  await page.route('**/migration-fixture', (route) =>
    route.fulfill({ contentType: 'text/html', body: '<!doctype html>' }),
  )
  await page.route('**/releases/index.json', (route) =>
    route.fulfill({ contentType: 'application/json', body: '{"releases":[]}' }),
  )
  await page.goto('/migration-fixture')
  const rows: HistoricalRow[] = [records].flat()
  const stores = Array.from(new Set(rows.map((row) => row.store)))
  const fixture = { rows, stores }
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
          const tx = db.transaction(input.stores, 'readwrite')
          tx.onabort = () => {
            db.close()
            reject(new Error('Cannot install historical row'))
          }
          tx.oncomplete = () => {
            db.close()
            resolve()
          }
          for (const row of input.rows) {
            tx.objectStore(row.store).put(row.value, row.key)
          }
        }
      }),
    fixture,
  )
  await page.goto(destination)
}
