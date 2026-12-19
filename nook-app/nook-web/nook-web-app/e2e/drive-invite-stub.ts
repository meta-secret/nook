import type { DriveFolderRequest } from './drive-folder-stub'

const files = 'https://www.googleapis.com/drive/v3/files'
const name = 'nook-device-invite.txt'
const query = `'root' in parents and 'me' in owners and name = '${name}' and appProperties has { key='nookDeviceInvite' and value='1' }`

/** The app's owned root file is separate from shared vault folders. Only
 * opaque envelopes pass through this fixture. Never return them to tests. */
export class DriveInviteStub {
  readonly #entries = new Map<string, { owner: string; body: string }>()
  published = 0
  listings = 0
  downloads = 0
  trashed = 0

  async handle(request: DriveFolderRequest): Promise<boolean> {
    const { route, url, fullUrl, method, bodyText, accountEmail } = request
    const params = new URL(fullUrl).searchParams
    const contentType = route.request().headers()['content-type']
    const metadata = (id: string) => ({
      id,
      ownedByMe: true,
      shared: false,
      trashed: false,
    })
    if (url === files && method === 'GET' && params.get('q') === query) {
      this.listings++
      const owned = [...this.#entries].filter(
        ([, file]) => file.owner === accountEmail,
      )
      const latest = owned.at(-1)
      await route.fulfill({
        json: {
          incompleteSearch: false,
          files: latest ? [metadata(latest[0])] : [],
        },
      })
      return true
    }
    if (
      url === 'https://www.googleapis.com/upload/drive/v3/files' &&
      method === 'POST' &&
      params.get('uploadType') === 'multipart' &&
      contentType?.includes('boundary=nook_invite')
    ) {
      const expected = JSON.stringify({
        name,
        parents: ['root'],
        appProperties: { nookDeviceInvite: '1' },
      })
      const parts = bodyText.split('--nook_invite')
      const body = parts[2]?.split('\r\n\r\n')[1]?.trim()
      if (!parts[1]?.includes(expected) || !body) {
        await route.fulfill({ status: 400, json: {} })
        return true
      }
      const id = 'e2e-private-invite-' + ++this.published
      this.#entries.set(id, { owner: accountEmail, body })
      await route.fulfill({ json: metadata(id) })
      return true
    }
    if (!url.startsWith(files + '/e2e-private-invite-')) return false
    const id = url.slice(files.length + 1)
    const entry = this.#entries.get(id)
    if (!entry || entry.owner !== accountEmail) {
      await route.fulfill({ status: 404, json: {} })
    } else if (method === 'GET' && params.get('alt') === 'media') {
      this.downloads++
      await route.fulfill({ contentType: 'text/plain', body: entry.body })
    } else if (method === 'PATCH' && bodyText === '{"trashed":true}') {
      this.trashed++
      this.#entries.delete(id)
      await route.fulfill({ json: { id, trashed: true } })
    } else {
      await route.fulfill({ status: 400, json: {} })
    }
    return true
  }
}
