import { Schema } from 'effect'
import { readFile } from 'node:fs/promises'
import path from 'node:path'
import { extensionSessionDocument } from '../../src/lib/extension-session-document'

export const fixtureAccount = {
  email: 'alice@example.com',
  clientId: 'user.7bdd08a2-280d-4dd0-8c5f-1987b22c3010',
  otherClientId: 'user.91b5997c-c1fb-4315-a99c-42c27d6e9fb0',
  clientSecret: 'synthetic-client-secret',
  masterPassword: 'test-vault-password',
}
const fixtureToken = 'synthetic-vault-access-token'
const identity = 'https://identity.bitwarden.com'
const sync = 'https://api.bitwarden.com/sync?excludeDomains=true'

const pausedRequest = Schema.Struct({
  requestId: Schema.String,
  request: Schema.Struct({
    url: Schema.String,
    method: Schema.String,
    headers: Schema.Record(Schema.String, Schema.String),
    postData: Schema.optionalKey(Schema.String),
  }),
})
type PausedRequest = typeof pausedRequest.Type

const decodeTargets = Schema.decodeUnknownSync(
  Schema.Array(
    Schema.Struct({
      url: Schema.String,
      webSocketDebuggerUrl: Schema.optionalKey(Schema.String),
    }),
  ),
)
const decodeMessage = Schema.decodeUnknownSync(
  Schema.Struct({
    id: Schema.optionalKey(Schema.Number),
    error: Schema.optionalKey(Schema.Unknown),
    method: Schema.optionalKey(Schema.String),
    params: Schema.optionalKey(Schema.Unknown),
  }),
)

function fixtureResponse(
  request: PausedRequest['request'],
  encryptedSync: string,
) {
  const { method, url, postData: body = '' } = request
  if (JSON.stringify(request).includes(fixtureAccount.masterPassword)) {
    throw new Error('Provider request included the local unlock password')
  }
  if (url === identity + '/connect/token' && method === 'POST') {
    const form = new URLSearchParams(body)
    if (
      form.get('grant_type') === 'client_credentials' &&
      form.get('scope') === 'api' &&
      (form.get('client_id') === fixtureAccount.clientId ||
        form.get('client_id') === fixtureAccount.otherClientId) &&
      form.get('client_secret') === fixtureAccount.clientSecret
    ) {
      return JSON.stringify({
        access_token: fixtureToken,
        token_type: 'Bearer',
      })
    }
  }
  if (url === identity + '/accounts/prelogin/password' && method === 'POST') {
    if (
      new Headers(request.headers).has('authorization') ||
      JSON.stringify(request.headers).includes(fixtureAccount.clientSecret)
    ) {
      throw new Error('Prelogin included credentials')
    }
    if (body === JSON.stringify({ email: fixtureAccount.email })) {
      return JSON.stringify({
        kdfSettings: { kdfType: 0, iterations: 100000 },
        salt: fixtureAccount.email,
      })
    }
  }
  if (url === sync && method === 'GET') {
    const headers = new Headers(request.headers)
    if (headers.get('authorization') === 'Bearer ' + fixtureToken)
      return encryptedSync
  }
  throw new Error('Unexpected provider request')
}

/**
 * Offscreen documents do not appear among Playwright's pages. Use the disposable
 * profile's local DevTools port to fulfill their HTTPS requests before dispatch.
 */
export async function mockOffscreenBitwarden(options: {
  userDataDir: string
  extensionId: string
  encryptedSync: string
}) {
  const portFile = await readFile(
    path.join(options.userDataDir, 'DevToolsActivePort'),
    'utf8',
  )
  const [port] = portFile.split('\n')
  const targets = decodeTargets(
    await (await fetch('http://127.0.0.1:' + port + '/json/list')).json(),
  )
  const offscreen = targets.find(
    (target) =>
      target.url ===
      'chrome-extension://' +
        options.extensionId +
        '/' +
        extensionSessionDocument,
  )
  if (!offscreen?.webSocketDebuggerUrl)
    throw new Error('The paired extension has no offscreen document')
  const socket = new WebSocket(offscreen.webSocketDebuggerUrl)
  const requests: string[] = []
  let rejectedRequests = 0
  let nextId = 2
  await new Promise<void>((resolve, reject) => {
    socket.addEventListener('open', () => {
      socket.send(
        JSON.stringify({
          id: 1,
          method: 'Fetch.enable',
          params: { patterns: [{ urlPattern: 'https://*' }] },
        }),
      )
    })
    socket.addEventListener('error', () =>
      reject(new Error('Could not attach provider fixture')),
    )
    socket.addEventListener('message', (event) => {
      const message = decodeMessage(JSON.parse(String(event.data)))
      if (message.id === 1) {
        if (message.error)
          reject(new Error('Could not enable provider interception'))
        else resolve()
        return
      }
      if (message.method !== 'Fetch.requestPaused') return
      if (!Schema.is(pausedRequest)(message.params)) {
        rejectedRequests++
        return
      }
      const { request, requestId } = message.params
      let body = '{}'
      let responseCode = 400
      try {
        body = fixtureResponse(request, options.encryptedSync)
        responseCode = 200
        requests.push(new URL(request.url).pathname)
      } catch {
        rejectedRequests++
      }
      socket.send(
        JSON.stringify({
          id: nextId++,
          method: 'Fetch.fulfillRequest',
          params: {
            requestId,
            responseCode,
            responseHeaders: [
              { name: 'Content-Type', value: 'application/json' },
            ],
            body: Buffer.from(body).toString('base64'),
          },
        }),
      )
    })
  })
  return {
    requests,
    get rejectedRequests() {
      return rejectedRequests
    },
    close: () => socket.close(),
  }
}
