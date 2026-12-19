import type { Request } from '@playwright/test'
import { NAMESPACE_CHILDREN_PATTERN } from './drive-stub'
import {
  disableLoginAutoUnlock,
  unlockVaultOnLogin,
  waitForVaultSyncIdle,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
} from './helpers'
import { expect, type Page } from './fixtures'
import { parseDriveEventQuery } from './event-log-stub'
import { requireRecord } from './helpers/guards'

/** Browser-side HTTP counts only. Signed URLs and event bodies are never recorded. */
export class IncrementalSyncRequests {
  accountChecks = 0
  inventories = 0
  probes = 0
  deltas = 0
  writes = 0
  eventReads = 0
  missingChecksums = 0
  missingZoneFields = 0

  constructor(page: Page) {
    page.on('request', (request) => {
      const url = new URL(request.url())
      const path = url.pathname
      const method = request.method()
      if (method === 'OPTIONS') return
      if (url.hostname === 'api.github.com') {
        if (path === '/user' && method === 'GET') this.accountChecks++
        if (path.includes('/contents/') && ['PUT', 'DELETE'].includes(method))
          this.writes++
        if (path.endsWith('/commits')) this.probes++
        if (path.includes('/compare/')) this.deltas++
        if (path.includes('/git/blobs/')) this.eventReads++
        if (path.includes('/git/trees/')) this.inventories++
        if (path.includes('/contents/') && method === 'GET') {
          if (path.endsWith('.yaml')) this.eventReads++
          else this.inventories++
        }
        if (path === '/graphql' && method === 'POST') this.writes++
      }
      if (url.hostname === 'www.googleapis.com') {
        const fields = url.searchParams.getAll('fields').join('')
        if (
          path === '/drive/v3/about' &&
          method === 'GET' &&
          (!fields ||
            fields.includes('permissionId') ||
            fields === 'user' ||
            fields === '*')
        )
          this.accountChecks++
        if (path === '/drive/v3/changes') {
          this.probes++
          this.deltas++
          if (!fields.includes('sha256Checksum')) this.missingChecksums++
        }
        if (path === '/drive/v3/files' && method === 'GET') {
          const [query = ''] = url.searchParams.getAll('q')
          const list = parseDriveEventQuery(query)
          if (list && 'parent' in list) {
            if (!list.digest) this.inventories++
            if (!fields.includes('sha256Checksum')) this.missingChecksums++
          }
        }
        if (url.searchParams.get('alt') === 'media') this.eventReads++
        if (path === '/upload/drive/v3/files' && method === 'POST')
          this.writes++
      }
      if (
        url.hostname === 'api.apple-cloudkit.com' &&
        method === 'GET' &&
        path.endsWith('/public/users/caller')
      )
        this.accountChecks++
      if (url.hostname === 'api.apple-cloudkit.com' && method === 'POST') {
        if (path.endsWith('/records/query')) this.inventories++
        if (path.endsWith('/records/modify')) this.writes++
        if (path.endsWith('/records/lookup')) this.eventReads++
        if (path.endsWith('/changes/zone')) {
          const { zones, desiredKeys } = requireRecord(
            request.postDataJSON(),
            'zone changes',
          )
          if (
            !Array.isArray(desiredKeys) ||
            !['location', 'event_id', 'content'].every((field) =>
              desiredKeys.includes(field),
            )
          )
            this.missingZoneFields++
          if (Array.isArray(zones))
            for (const zone of zones) {
              if (requireRecord(zone, 'change cursor').syncToken) {
                this.probes++
                this.deltas++
              } else this.inventories++
            }
        }
      }
    })
  }

  expectIncremental() {
    expect(this.inventories, 'no full inventory on a warm session').toBe(0)
    expect(this.missingChecksums, 'Drive must request file checksums').toBe(0)
    expect(
      this.missingZoneFields,
      'CloudKit must request the full signed event',
    ).toBe(0)
    expect(this.probes).toBeGreaterThan(0)
  }

  expectUnchanged() {
    this.expectIncremental()
    expect(this.writes).toBe(0)
    expect(this.eventReads).toBe(0)
  }
}

export async function completedSync(page: Page) {
  await waitForVaultSyncIdle(page)
  // A queued provider refresh can still own the operation. Retry only a skipped
  // request. A provider error must fail the test, never be masked by a retry.
  await expect
    .poll(
      () =>
        page.evaluate(async () => {
          const vault = window.__nookVault
          if (!vault) throw new Error('Missing vault session')
          const result = await vault.manualSync()
          if (result.isErr()) throw new Error(result.error.translationKey)
          return result.value
        }),
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    .toBe('synced')
}

// Count startup requests too. No in-memory manager survives navigation.
export async function restartAndSync(page: Page) {
  await disableLoginAutoUnlock(page)
  const requests = new IncrementalSyncRequests(page)
  await page.reload()
  await unlockVaultOnLogin(page)
  await completedSync(page)
  expect(
    requests.accountChecks,
    'fresh account check on restart',
  ).toBeGreaterThan(0)
  return requests
}

export function watchDriveWrites(reader: Page) {
  const writes: string[] = []
  reader.on('request', (request) => {
    const url = new URL(request.url())
    if (
      url.hostname === 'www.googleapis.com' &&
      ['POST', 'PUT', 'PATCH', 'DELETE'].includes(request.method())
    ) {
      writes.push(request.method())
    }
  })

  return writes
}

/** From choosing Drive through the first invite. Keep aggregate counts only. */
export async function watchDriveSetup(page: Page) {
  // Freeze just before discovery so the test server's 500 ms periodic sync
  // cannot overlap the initial connection and its invite mount.
  await page.clock.pauseAt(new Date(Date.now() + 1_000))
  const counts = {
    total: 0,
    account: 0,
    changes: 0,
    folderLists: 0,
    bodies: 0,
    uploads: 0,
  }
  const count = (request: Request) => {
    const url = new URL(request.url())
    if (url.hostname !== 'www.googleapis.com' || request.method() === 'OPTIONS')
      return
    counts.total++
    if (url.pathname === '/drive/v3/about') counts.account++
    if (url.pathname === '/drive/v3/changes') counts.changes++
    if (url.pathname === '/drive/v3/files' && request.method() === 'GET') {
      const [query = ''] = url.searchParams.getAll('q')
      if (NAMESPACE_CHILDREN_PATTERN.test(query)) counts.folderLists++
    }
    if (url.searchParams.get('alt') === 'media') counts.bodies++
    if (url.pathname === '/upload/drive/v3/files') counts.uploads++
  }
  page.on('request', count)
  return async ({
    total,
    folderLists,
  }: {
    total: number
    folderLists: number
  }) => {
    try {
      await expect(page.getByTestId('drive-add-my-device')).toBeEnabled({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      // Allow the invite to mount and drain the current storage queue.
      await page.clock.runFor(32)
      await page.evaluate(async () => {
        const vault = window.__nookVault
        if (!vault) throw new Error('Missing vault session')
        await vault.waitForStorageChain()
      })
    } finally {
      page.off('request', count)
      await page.clock.resume()
    }
    // A duplicate roster pull lists two more child folders before the invite.
    // Its mandatory mount revalidation only looks up folders by name, so
    // its timing cannot mask those extra listings.
    expect(counts.folderLists).toBeGreaterThan(0)
    expect(counts.folderLists).toBeLessThanOrEqual(folderLists)
    expect(counts.total, JSON.stringify(counts)).toBeLessThanOrEqual(total)
    expect(counts.account).toBeGreaterThan(0)
    expect(counts.account).toBeLessThanOrEqual(7)
    expect(counts.uploads).toBeGreaterThan(0)
  }
}
