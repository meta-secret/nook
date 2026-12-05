import { expect, test } from 'vitest'
import { GithubTreeStub } from '../../../e2e/github-tree-stub'
import { CloudKitZoneChanges } from '../../../e2e/icloud-stub'
import { DriveChangesStub } from '../../../e2e/drive-changes-stub'

test('GitHub tree reads stay pinned across concurrent uploads and removal', () => {
  const trees = new GithubTreeStub()
  const files = new Map([['first', 'one']])
  trees.changed()
  const first = trees.head(files)
  expect(first).toMatch(/^[0-9a-f]{40}$/)
  expect(trees.head(files)).toBe(first)
  files.set('second', 'two')
  trees.changed()
  const second = trees.head(files)
  expect(second).not.toBe(first)
  files.clear()
  trees.changed()
  expect(trees.read(first)).toMatchObject({
    json: {
      sha: first,
      tree: [{ path: 'first', type: 'blob' }],
      truncated: false,
    },
  })
  expect(trees.read(second)).toMatchObject({
    json: { tree: [{ path: 'first' }, { path: 'second' }] },
  })
  expect(trees.read(trees.head(files))).toMatchObject({ json: { tree: [] } })
  expect(trees.read('missing')).toMatchObject({ status: 404 })
})

test('CloudKit pages stay scoped and report deletions only to returning readers', () => {
  const changes = new CloudKitZoneChanges()
  const zoneID = { zoneName: 'vault', ownerRecordName: 'owner' }
  const request = { zoneID }
  const first = {
    recordName: 'first',
    recordType: 'NookLogEvent',
    fields: { location: { value: 'scope' }, event_id: { value: 'event' } },
  }
  const second = { ...first, recordName: 'second' }
  changes.record('vault', first)
  changes.record('other', first)
  changes.record('vault', second)
  const initial = changes.page(request, 1)
  expect(initial).toMatchObject({ records: [first], moreComing: true })
  const resume = { zoneID, syncToken: initial.syncToken }
  const last = changes.page(resume, 1)
  expect(last).toMatchObject({ records: [second], moreComing: false })
  const current = { zoneID, syncToken: last.syncToken }
  expect(changes.page(current, 10)).toMatchObject({
    records: [],
    syncToken: last.syncToken,
  })
  const deletion = { recordName: 'first', deleted: true } as const
  changes.record('vault', deletion)
  expect(changes.page(current, 10)).toMatchObject({ records: [deletion] })
  expect(changes.page(request, 10)).toMatchObject({ records: [second] })
  const foreign = { ...current, zoneID: { zoneName: 'other' } }
  expect(changes.page(foreign, 10)).toMatchObject({
    serverErrorCode: 'CHANGE_TOKEN_EXPIRED',
  })
  expect(changes.incrementalZoneReads).toBe(3)
})

test('Drive exposes old-writer uploads, paginated removals, and a stable no-change cursor', () => {
  const feed = new DriveChangesStub()
  const url = 'https://www.googleapis.com/drive/v3/changes'
  expect(feed.read(new URL(url + '/startPageToken'))).toMatchObject({
    json: { startPageToken: '0' },
  })
  feed.upload('file', 'parent', 'digest')
  feed.remove('file')
  const first = new URL(url + '?pageToken=0&pageSize=1')
  expect(feed.read(first)).toMatchObject({
    json: {
      changes: [
        {
          fileId: 'file',
          removed: false,
          file: {
            parents: ['parent'],
            appProperties: { event_id: 'sha256u:digest' },
          },
        },
      ],
      nextPageToken: '1',
    },
  })
  expect(feed.read(new URL(url + '?pageToken=1'))).toMatchObject({
    json: {
      changes: [{ fileId: 'file', removed: true }],
      newStartPageToken: '2',
    },
  })
  expect(feed.read(new URL(url + '?pageToken=2'))).toMatchObject({
    json: { changes: [], newStartPageToken: '2' },
  })
  expect(feed.read(new URL(url + '?pageToken=expired'))).toMatchObject({
    status: 410,
  })
})
