import { createHash } from 'node:crypto'
import { DRIVE_STUB_CREATED_TIME } from './drive-folder-stub'

type ChangedDriveFile = {
  id: string
  name: string
  parents: string[]
  mimeType: string
  sha256Checksum?: string
  appProperties?: { event_id: string }
}
type EventUpload = {
  url: URL
  id: string
  parent: string
  digest: string
  content: string
}
type DriveChange =
  | { fileId: string; removed: true }
  | {
      fileId: string
      removed: false
      file: ChangedDriveFile & { trashed: false; createdTime: string }
    }

/** Shared by the in-memory and disk-backed Drive providers. Cursors refer to
 * positions in the log, so reading a page never consumes another device's changes. */
export class DriveChangesStub {
  private readonly changes: DriveChange[] = []

  private visibleChanges = this.changes

  /** Keep cursors at the current end of the feed while uploads remain readable. */
  holdChanges() {
    this.visibleChanges = this.changes.slice()
    return () => {
      this.visibleChanges = this.changes
    }
  }

  record(file: ChangedDriveFile) {
    const stored = {
      ...file,
      trashed: false as const,
      createdTime: DRIVE_STUB_CREATED_TIME,
    }
    this.changes.push({
      fileId: file.id,
      removed: false,
      file: stored,
    })
    return stored
  }

  upload({ url, id, parent, digest, content }: EventUpload) {
    const file: ChangedDriveFile = {
      id,
      name: `${digest}.yaml`,
      sha256Checksum: driveEventChecksum(content),
      parents: [parent],
      mimeType: 'application/octet-stream',
      appProperties: { event_id: `sha256u:${digest}` },
    }
    const stored = this.record(file)
    const [selection = 'id,name,mimeType'] = url.searchParams.getAll('fields')
    const fields = new Set(selection.split(','))
    return Object.fromEntries(
      Object.entries(stored).filter(([key]) => fields.has(key)),
    )
  }

  remove(fileId: string) {
    this.changes.push({ fileId, removed: true })
  }

  read(url: URL, method = 'GET') {
    const headers = { 'access-control-allow-origin': '*' }
    return { headers, ...this.response(url, method) }
  }

  private response(url: URL, method: string) {
    if (method !== 'GET') return { status: 405, body: '{}' }
    if (url.pathname === '/drive/v3/changes/startPageToken') {
      return { json: { startPageToken: String(this.visibleChanges.length) } }
    }
    if (url.pathname !== '/drive/v3/changes') return { status: 404, body: '{}' }
    const [token = ''] = url.searchParams.getAll('pageToken')
    const [size = '1000'] = url.searchParams.getAll('pageSize')
    const start = Number(token)
    const limit = Number(size)
    if (
      String(start) !== token ||
      !Number.isSafeInteger(start) ||
      start < 0 ||
      start > this.visibleChanges.length
    )
      return { status: 410, json: { error: { message: 'Invalid page token' } } }
    if (!Number.isSafeInteger(limit) || limit < 1 || limit > 1000)
      return { status: 400, json: { error: { message: 'Invalid page size' } } }
    const changes = this.visibleChanges.slice(start, start + limit)
    const end = start + changes.length
    if (end < this.visibleChanges.length)
      return { json: { changes, nextPageToken: String(end) } }
    return { json: { changes, newStartPageToken: String(end) } }
  }
}

export function driveEventChecksum(content: string) {
  return createHash('sha256').update(content).digest('hex')
}

/** Drive honors the requested page size up to its one-thousand-file limit. */
export function driveEventPage<T>(url: URL, entries: readonly T[]) {
  const [token = '0'] = url.searchParams.getAll('pageToken')
  const [requested = '100'] = url.searchParams.getAll('pageSize')
  const start = Number(token)
  const size = Number(requested)
  if (
    !Number.isSafeInteger(start) ||
    start < 0 ||
    start > entries.length ||
    !Number.isSafeInteger(size) ||
    size < 1
  )
    return { status: 400, body: '{}' }
  const files = entries.slice(start, start + Math.min(size, 1000))
  const end = start + files.length
  if (end < entries.length)
    return {
      json: { files, incompleteSearch: false, nextPageToken: String(end) },
    }
  return { json: { files, incompleteSearch: false } }
}
