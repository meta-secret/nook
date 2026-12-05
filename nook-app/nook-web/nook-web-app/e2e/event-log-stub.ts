import type { Route } from '@playwright/test'

export const EVENT_DIGEST_PATTERN = '[A-Za-z0-9_-]{43}'

export enum EventMultipartParseKind {
  Invalid = 'invalid',
  Valid = 'valid',
}

export type EventMultipartParse =
  | { kind: EventMultipartParseKind.Invalid }
  | {
      kind: EventMultipartParseKind.Valid
      digest: string
      content: string
    }

export function parseEventMultipart(body: string): EventMultipartParse {
  const eventId = body.match(
    new RegExp(`"event_id"\\s*:\\s*"sha256u:(${EVENT_DIGEST_PATTERN})"`),
  )?.[1]
  const nameDigest = body.match(
    new RegExp(`"name"\\s*:\\s*"(${EVENT_DIGEST_PATTERN})\\.yaml"`),
  )?.[1]
  const [digest = nameDigest] = [eventId]
  if (!digest) return { kind: EventMultipartParseKind.Invalid }
  const markers = [
    '\r\nContent-Type: application/x-yaml\r\n\r\n',
    '\r\nContent-Type: application/json\r\n\r\n',
  ]
  const marker = markers.find((candidate) => body.includes(candidate))
  if (!marker) return { kind: EventMultipartParseKind.Invalid }
  const contentStart = body.indexOf(marker) + marker.length
  const end = body.indexOf('\r\n--nook_event_boundary--', contentStart)
  const content =
    end === -1 ? body.slice(contentStart) : body.slice(contentStart, end)
  return { kind: EventMultipartParseKind.Valid, digest, content }
}

export async function fulfillEventMetadata(
  route: Route,
  id: string,
  digest: string,
  checksumPrefix: string,
): Promise<void> {
  await route.fulfill({
    status: 200,
    contentType: 'application/json',
    body: JSON.stringify({
      id,
      name: `${digest}.yaml`,
      md5Checksum: `${checksumPrefix}${digest}`,
    }),
  })
}

// Drive's name-contains operator matches prefixes. Enumerate the parent instead,
// retaining exact-name lookups for a single immutable event.
const driveEventQuery = new RegExp(
  String.raw`^(?:name\s*=\s*'(${EVENT_DIGEST_PATTERN})\.yaml' and )?'((?:[^'\\]|\\.)+)' in parents and trashed\s*=\s*false$`,
)

export function parseDriveEventQuery(query: string) {
  if (query.includes("name contains '.yaml'"))
    return { status: 400, body: 'Invalid Drive event filter' }
  const match = driveEventQuery.exec(query)
  if (!match?.[2]) return false
  return { parent: match[2].replace(/\\(.)/g, '$1'), digest: match[1] }
}
