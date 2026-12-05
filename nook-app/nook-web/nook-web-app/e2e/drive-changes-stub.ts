import { DRIVE_STUB_CREATED_TIME } from './drive-folder-stub'

type ChangedDriveFile = {
  id: string
  name: string
  parents: string[]
  mimeType: string
  appProperties?: { event_id: string }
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

  record(file: ChangedDriveFile) {
    this.changes.push({
      fileId: file.id,
      removed: false,
      file: { ...file, trashed: false, createdTime: DRIVE_STUB_CREATED_TIME },
    })
  }

  upload(id: string, parent: string, digest: string) {
    const file: ChangedDriveFile = {
      id,
      name: `${digest}.yaml`,
      parents: [parent],
      mimeType: 'application/octet-stream',
      appProperties: { event_id: `sha256u:${digest}` },
    }
    this.record(file)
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
      return { json: { startPageToken: String(this.changes.length) } }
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
      start > this.changes.length
    )
      return { status: 410, json: { error: { message: 'Invalid page token' } } }
    if (!Number.isSafeInteger(limit) || limit < 1 || limit > 1000)
      return { status: 400, json: { error: { message: 'Invalid page size' } } }
    const changes = this.changes.slice(start, start + limit)
    const end = start + changes.length
    if (end < this.changes.length)
      return { json: { changes, nextPageToken: String(end) } }
    return { json: { changes, newStartPageToken: String(end) } }
  }
}
