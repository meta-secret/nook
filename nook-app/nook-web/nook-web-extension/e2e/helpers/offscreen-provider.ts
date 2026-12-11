import { Schema } from 'effect'
import { readFile } from 'node:fs/promises'
import path from 'node:path'
import { extensionSessionDocument } from '../../src/lib/extension-session-document'

const pausedRequest = Schema.Struct({
  requestId: Schema.String,
  request: Schema.Struct({
    url: Schema.String,
    method: Schema.String,
    headers: Schema.Record(Schema.String, Schema.String),
    postData: Schema.optionalKey(Schema.String),
  }),
})
export type PausedRequest = typeof pausedRequest.Type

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

/**
 * Offscreen documents do not appear among Playwright's pages. Use the disposable
 * profile's local DevTools port to fulfill their HTTPS requests before dispatch.
 */
export async function mockOffscreenProvider(options: {
  userDataDir: string
  extensionId: string
  respond: (request: PausedRequest['request']) => string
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
        body = options.respond(request)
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
