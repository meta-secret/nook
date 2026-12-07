import { expect, test } from 'vitest'
import { driveAccount } from '../../../e2e/google-identity-stub'
import { githubBlobSha, GithubTreeStub } from '../../../e2e/github-tree-stub'
import { parseDriveEventQuery } from '../../../e2e/event-log-stub'
import { CloudKitZoneChanges, requestZone } from '../../../e2e/icloud-stub'
import {
  driveEventPage,
  DriveChangesStub,
} from '../../../e2e/drive-changes-stub'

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
  const zone = requestZone(request)
  const other = { zoneID: { ...zoneID, zoneName: 'other' } }
  const first = {
    recordName: 'first',
    recordType: 'NookLogEvent',
    fields: { location: { value: 'scope' }, event_id: { value: 'event' } },
  }
  const second = { ...first, recordName: 'second' }
  changes.record(zone, first)
  changes.record(requestZone(other), first)
  changes.record(zone, second)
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
  changes.record(zone, deletion)
  expect(changes.page(current, 10)).toMatchObject({ records: [deletion] })
  expect(changes.page(request, 10)).toMatchObject({ records: [second] })
  const foreign = { ...current, ...other }
  expect(changes.page(foreign, 10)).toMatchObject({
    serverErrorCode: 'CHANGE_TOKEN_EXPIRED',
  })
  const differentOwner = {
    zoneID: { ...zoneID, ownerRecordName: 'other-owner' },
  }
  const crossed = { ...current, ...differentOwner }
  expect(changes.page(crossed, 10)).toMatchObject({
    serverErrorCode: 'CHANGE_TOKEN_EXPIRED',
  })
  expect(changes.page(differentOwner, 10)).toMatchObject({ records: [] })
  expect(changes.incrementalZoneReads).toBe(3)
})

test('Drive permission identity is stable per account across sign-ins', () => {
  const owner = driveAccount('owner@example.com')
  expect(owner.permissionId).toMatch(/^[0-9]{20}$/)
  expect(driveAccount('Owner@example.com').permissionId).toBe(
    owner.permissionId,
  )
  expect(driveAccount('other@example.com').permissionId).not.toBe(
    owner.permissionId,
  )
})

test('Drive exposes old-writer uploads, paginated removals, and a stable no-change cursor', () => {
  const feed = new DriveChangesStub()
  const url = 'https://www.googleapis.com/drive/v3/changes'
  expect(feed.read(new URL(url + '/startPageToken'))).toMatchObject({
    json: { startPageToken: '0' },
  })
  const created = feed.upload({
    url: new URL(
      'https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart&fields=id,parents',
    ),
    id: 'file',
    parent: 'parent',
    digest: 'digest',
    content: 'abc',
  })
  expect(created).toEqual({ id: 'file', parents: ['parent'] })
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
            sha256Checksum:
              'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',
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

test('Drive lists one parent or one exact file, rejecting the misleading suffix filter', () => {
  const scope = "'owner\\'s-folder' in parents and trashed=false"
  expect(parseDriveEventQuery(scope)).toMatchObject({
    parent: "owner's-folder",
  })
  const digest = 'x'.repeat(43)
  expect(parseDriveEventQuery(`name = '${digest}.yaml' and ${scope}`)).toEqual({
    parent: "owner's-folder",
    digest,
  })
  expect(
    parseDriveEventQuery(`name contains '.yaml' and ${scope}`),
  ).toMatchObject({ status: 400 })
  expect(parseDriveEventQuery('trashed=false')).toBe(false)
})

test('GitHub compares pinned commits and rejects a stale publisher atomically', () => {
  const trees = new GithubTreeStub()
  const files = new Map([['meta-secret-nook/base', 'one']])
  trees.changed(files)
  const initial = trees.latest(files)
  const repo = 'owner/name'
  const path = 'meta-secret-nook/new'
  const publish = (expectedHeadOid: string, value: string) => {
    const body = {
      variables: {
        input: {
          branch: { repositoryNameWithOwner: repo, branchName: 'main' },
          expectedHeadOid,
          fileChanges: {
            additions: [
              { path, contents: Buffer.from(value).toString('base64') },
            ],
          },
          message: { headline: 'event' },
        },
      },
    }
    return trees.publish(repo, files, body)
  }
  const published = publish(initial.sha, 'two')
  const second = trees.latest(files)
  expect(published).toMatchObject({
    json: {
      data: { createCommitOnBranch: { commit: { oid: second.sha } } },
    },
  })
  expect(publish(initial.sha, 'stale')).toMatchObject({
    json: { errors: [{ type: 'UNPROCESSABLE' }] },
  })
  expect(trees.latest(files)).toEqual(second)
  expect(files.get(path)).toBe('two')
  expect(trees.compare(initial.sha + '...' + second.sha)).toMatchObject({
    json: {
      status: 'ahead',
      ahead_by: 1,
      behind_by: 0,
      total_commits: 1,
      base_commit: { sha: initial.sha },
      merge_base_commit: { sha: initial.sha },
      commits: [{ sha: second.sha }],
      files: [
        {
          filename: path,
          status: 'added',
          sha: githubBlobSha('two'),
        },
      ],
    },
  })
  // GraphQL additions can overwrite on a matching head. A permissive stub must not hide this risk.
  publish(second.sha, 'replacement')
  const third = trees.latest(files)
  expect(trees.content(second.sha, path)).toBe('two')
  expect(trees.blob(githubBlobSha('two'))).toMatchObject({
    json: { encoding: 'base64', content: 'dHdv' },
  })
  expect(trees.content(third.sha, path)).toBe('replacement')
  expect(trees.compare(second.sha + '...' + third.sha)).toMatchObject({
    json: { files: [{ filename: path, status: 'modified' }] },
  })
  files.clear()
  trees.changed(files)
  const last = trees.latest(files)
  expect(trees.compare(third.sha + '...' + last.sha)).toMatchObject({
    json: {
      files: [
        {
          filename: 'meta-secret-nook/base',
          status: 'removed',
          sha: githubBlobSha('one'),
        },
        {
          filename: path,
          status: 'removed',
          sha: githubBlobSha('replacement'),
        },
      ],
    },
  })
  expect(trees.compare('missing...' + last.sha)).toMatchObject({ status: 404 })
})

test('Drive exact-name lookup reports duplicate files on subsequent pages', () => {
  const name = 'duplicate.yaml'
  const entries = [
    { name, id: 'first' },
    { name, id: 'second' },
  ]
  const url = new URL('https://www.googleapis.com/drive/v3/files?pageSize=1')
  expect(driveEventPage(url, entries)).toEqual({
    json: { files: [entries[0]], incompleteSearch: false, nextPageToken: '1' },
  })
  url.searchParams.set('pageToken', '1')
  expect(driveEventPage(url, entries)).toEqual({
    json: { files: [entries[1]], incompleteSearch: false },
  })
})
