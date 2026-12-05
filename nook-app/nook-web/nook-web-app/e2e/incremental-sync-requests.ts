import { expect, type Page } from './fixtures'
import { parseDriveEventQuery } from './event-log-stub'
import { requireRecord } from './helpers/guards'

/** Browser-side HTTP counts only. Signed URLs and event bodies are never recorded. */
export class IncrementalSyncRequests {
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
