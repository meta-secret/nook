import { ok } from 'node:assert/strict'
import { readStringProperty } from './helpers/guards'
import {
  isScalar,
  parseDocument,
  Scalar,
  visit,
  type visitor,
  parse as parseYaml,
  stringify as stringifyYaml,
} from 'yaml'

type ProjectionRow = {
  id: string
  data: string
}

type StoredSecretRecord = ProjectionRow & { type: string }

type AuthYamlRecord = {
  pk_id: string
  secrets_key: string
  members_key: string
}

type MembersYamlRecord = {
  pk_id: string
  ciphertext: string
}

type StoredVaultYaml = {
  secrets: ProjectionRow[]
  auth: AuthYamlRecord[]
  joins: ProjectionRow[]
  members: MembersYamlRecord[]
  sentinel_shares: ProjectionRow[]
}

type EventSecretRecord = {
  id: string
  type: string
  ciphertext: string
}

type VaultEventOperation = {
  type?: string
  secrets?: EventSecretRecord[]
  secret?: EventSecretRecord
  secret_id?: string
  old_id?: string
  new_secret?: EventSecretRecord
  chosen_secret_id?: string
  rejected_secret_ids?: string[]
  device_id?: string
  encryption_public_key?: string
  secrets_key_ciphertext?: string
  members_key_ciphertext?: string
  shares?: Array<{ device_id?: string; ciphertext?: string }>
}

type VaultEventYaml = {
  created_at: string
  operations: VaultEventOperation[]
}

enum VaultYamlOptionalStringStateKind {
  Absent = 'absent',
  Present = 'present',
}

type VaultYamlOptionalStringState =
  | { kind: VaultYamlOptionalStringStateKind.Absent }
  | { kind: VaultYamlOptionalStringStateKind.Present; value: string }

class VaultYamlDecoder {
  decodeStoredVault(value: unknown): StoredVaultYaml {
    const envelope = this.decodeObject(value, 'vault YAML')
    ok(
      envelope.version === 'V2' && Object.keys(envelope).length === 2,
      'Unsupported vault projection',
    )
    const vaultValue = this.decodeObject(envelope.data, 'projection data')
    ok(!('schema_version' in vaultValue), 'Invalid projection data')
    const {
      auth = [],
      joins = [],
      members = [],
      sentinel_shares = [],
    } = vaultValue
    return {
      secrets: this.decodeStoredSecrets(vaultValue.secrets),
      auth: this.decodeAuthRecords(auth),
      joins: this.decodeStoredSecrets(joins),
      members: this.decodeMembers(members),
      sentinel_shares: this.decodeStoredSecrets(sentinel_shares),
    }
  }

  decodeEvent(value: unknown): VaultEventYaml {
    const event = this.decodeObject(value, 'event YAML')
    ok(event.schema_version === 3, 'Unsupported vault event schema')
    ok(
      readStringProperty(event, 'signature', 'event YAML').startsWith(
        'ed25519:',
      ),
      'Expected signed vault event',
    )
    ok(Array.isArray(event.operations), 'Missing event operations')
    return {
      created_at: readStringProperty(event, 'created_at', 'event YAML'),
      operations: event.operations.map((operation) =>
        this.decodeOperation(operation),
      ),
    }
  }

  decodeJoin(value: unknown): { deviceId: string; publicKey: string } {
    const payload = this.decodeObject(value, 'join YAML')
    return {
      deviceId: readStringProperty(payload, 'device_id', 'join YAML'),
      publicKey: readStringProperty(payload, 'public_key', 'join YAML'),
    }
  }

  private decodeObject(value: unknown, label: string): Record<string, unknown> {
    if (!value || typeof value !== 'object' || Array.isArray(value)) {
      throw new TypeError(`${label} must be an object`)
    }
    return Object.fromEntries(Object.entries(value))
  }

  private optionalString(
    value: Record<string, unknown>,
    key: string,
  ): VaultYamlOptionalStringState {
    if (!(key in value)) {
      return { kind: VaultYamlOptionalStringStateKind.Absent }
    }
    const field: unknown = Reflect.get(value, key)
    if (typeof field !== 'string')
      throw new TypeError(`${key} must be a string`)
    return { kind: VaultYamlOptionalStringStateKind.Present, value: field }
  }

  private decodeStoredSecrets(value: unknown): ProjectionRow[] {
    if (!Array.isArray(value)) throw new TypeError('secrets must be an array')
    return value.map((entry) => {
      const secret = this.decodeObject(entry, 'secret')
      const declaration = this.decodeObject(secret.type, 'record declaration')
      ok(declaration.version === 'V2', 'Unsupported record declaration')
      const row = this.decodeObject(declaration.data, 'record declaration data')
      switch (row.kind) {
        case 'secret': {
          const secretType = this.decodeObject(row.secret, 'secret type')
          ok(
            secretType.version === 'V1' && typeof secretType.data === 'string',
            'Unsupported secret type',
          )
          break
        }
        case 'undeclared':
          break
        default:
          throw new TypeError('Unsupported record kind')
      }
      const id = readStringProperty(secret, 'id', 'projection record')
      const data = readStringProperty(secret, 'data', 'projection record')
      ok(id && data, 'Missing projection record fields')
      return { id, data }
    })
  }

  private decodeAuthRecords(value: unknown): AuthYamlRecord[] {
    if (!Array.isArray(value)) throw new TypeError('auth must be an array')
    return value.map((entry) => {
      const auth = this.decodeObject(entry, 'auth record')
      const pk_id = this.optionalString(auth, 'pk_id')
      const secrets_key = this.optionalString(auth, 'secrets_key')
      const members_key = this.optionalString(auth, 'members_key')
      if (
        pk_id.kind !== VaultYamlOptionalStringStateKind.Present ||
        secrets_key.kind !== VaultYamlOptionalStringStateKind.Present ||
        members_key.kind !== VaultYamlOptionalStringStateKind.Present ||
        !pk_id.value ||
        !secrets_key.value ||
        !members_key.value
      ) {
        throw new TypeError('auth record fields are invalid')
      }
      return {
        pk_id: pk_id.value,
        secrets_key: secrets_key.value,
        members_key: members_key.value,
      }
    })
  }

  private decodeMembers(value: unknown): MembersYamlRecord[] {
    if (!Array.isArray(value)) throw new TypeError('members must be an array')
    return value.map((entry) => {
      const member = this.decodeObject(entry, 'member')
      const pk_id = this.optionalString(member, 'pk_id')
      const ciphertext = this.optionalString(member, 'ciphertext')
      if (
        pk_id.kind !== VaultYamlOptionalStringStateKind.Present ||
        ciphertext.kind !== VaultYamlOptionalStringStateKind.Present ||
        !pk_id.value ||
        !ciphertext.value
      )
        throw new TypeError('member fields are invalid')
      return { pk_id: pk_id.value, ciphertext: ciphertext.value }
    })
  }

  private decodeOperation(value: unknown): VaultEventOperation {
    const operationValue = this.decodeObject(value, 'event operation')
    const operation: VaultEventOperation = {}
    const stringFields = [
      'type',
      'secret_id',
      'old_id',
      'chosen_secret_id',
      'device_id',
      'encryption_public_key',
      'secrets_key_ciphertext',
      'members_key_ciphertext',
    ] as const
    for (const field of stringFields) {
      const decoded = this.optionalString(operationValue, field)
      if (decoded.kind === VaultYamlOptionalStringStateKind.Present) {
        operation[field] = decoded.value
      }
    }
    if ('secrets' in operationValue)
      operation.secrets = this.decodeEventSecrets(operationValue.secrets)
    if ('secret' in operationValue)
      operation.secret = this.decodeEventSecret(operationValue.secret)
    if ('new_secret' in operationValue)
      operation.new_secret = this.decodeEventSecret(operationValue.new_secret)
    if ('rejected_secret_ids' in operationValue) {
      operation.rejected_secret_ids = this.decodeStringList(
        operationValue.rejected_secret_ids,
      )
    }
    if ('shares' in operationValue)
      operation.shares = this.decodeShares(operationValue.shares)
    return operation
  }

  private decodeEventSecrets(value: unknown): EventSecretRecord[] {
    if (!Array.isArray(value))
      throw new TypeError('event secrets must be an array')
    return value.map((entry) => this.decodeEventSecret(entry))
  }

  private decodeEventSecret(value: unknown): EventSecretRecord {
    const eventSecret = this.decodeObject(value, 'event secret')
    return {
      id: readStringProperty(eventSecret, 'id', 'event secret'),
      ciphertext: readStringProperty(eventSecret, 'ciphertext', 'event secret'),
      type: readStringProperty(eventSecret, 'type', 'event secret'),
    }
  }

  private decodeStringList(value: unknown): string[] {
    if (!Array.isArray(value))
      throw new TypeError('string list must be an array')
    return value.map((entry) => {
      if (typeof entry !== 'string')
        throw new TypeError('string list value is invalid')
      return entry
    })
  }

  private decodeShares(
    value: unknown,
  ): Array<{ device_id?: string; ciphertext?: string }> {
    if (!Array.isArray(value)) throw new TypeError('shares must be an array')
    return value.map((entry) => {
      const shareValue = this.decodeObject(entry, 'share')
      const share: { device_id?: string; ciphertext?: string } = {}
      const deviceId = this.optionalString(shareValue, 'device_id')
      const ciphertext = this.optionalString(shareValue, 'ciphertext')
      if (deviceId.kind === VaultYamlOptionalStringStateKind.Present) {
        share.device_id = deviceId.value
      }
      if (ciphertext.kind === VaultYamlOptionalStringStateKind.Present) {
        share.ciphertext = ciphertext.value
      }
      return share
    })
  }
}

const vaultYamlDecoder = new VaultYamlDecoder()

export type VaultYamlSnapshot = {
  raw: string
  secretIds: string[]
  authPkIds: string[]
  joinEntries: Array<{ deviceId: string; publicKey: string }>
  memberPkIds: string[]
  /** Count of sentinel share records / issued share payloads observed. */
  sentinelShareCount: number
}

function parseJoinValue(value: string): {
  deviceId: string
  publicKey: string
} {
  const parsed: unknown = JSON.parse(value)
  return vaultYamlDecoder.decodeJoin(parsed)
}

export function parseVaultYamlSnapshot(yaml: string): VaultYamlSnapshot {
  const parsed: unknown = parseYaml(yaml)
  const vault = vaultYamlDecoder.decodeStoredVault(parsed)

  const secretIds = vault.secrets.map((record) => record.id)
  const authPkIds = vault.auth.map((record) => record.pk_id)
  const memberPkIds = vault.members.map((record) => record.pk_id)
  const joinEntries = vault.joins.map((record) => parseJoinValue(record.data))
  const sentinelShareCount = vault.sentinel_shares.length

  return {
    raw: yaml,
    secretIds,
    authPkIds,
    joinEntries,
    memberPkIds,
    sentinelShareCount,
  }
}

enum EventSecretParseKind {
  Invalid = 'invalid',
  Valid = 'valid',
}

type EventSecretParse =
  | { kind: EventSecretParseKind.Invalid }
  | { kind: EventSecretParseKind.Valid; secret: StoredSecretRecord }

function eventSecretToStored(secret?: EventSecretRecord): EventSecretParse {
  if (!secret?.id) return { kind: EventSecretParseKind.Invalid }
  return {
    kind: EventSecretParseKind.Valid,
    secret: {
      id: secret.id,
      type: secret.type,
      data: secret.ciphertext,
    },
  }
}

function sortEventYamls(eventYamls: string[]): VaultEventYaml[] {
  return eventYamls
    .map((yaml) => {
      const document = parseDocument(yaml)
      const [error] = document.errors
      if (error) throw error
      // A bare hexadecimal AppId can look like a decimal or exponent to YAML.
      const preserveDeviceIds: visitor = {
        Pair(_key, { key, value }) {
          if (
            isScalar(key) &&
            key.value === 'device_id' &&
            isScalar(value) &&
            value.type === Scalar.PLAIN &&
            !value.tag &&
            typeof value.value === 'number' &&
            typeof value.source === 'string' &&
            /^[0-9a-f]{16}$/.test(value.source)
          ) {
            value.value = value.source
          }
        },
      }
      visit(document, preserveDeviceIds)
      const parsed: unknown = document.toJS()
      return vaultYamlDecoder.decodeEvent(parsed)
    })
    .sort((left, right) => left.created_at.localeCompare(right.created_at))
}

/** Materialize the e2e-visible remote state from immutable provider event YAML. */
export function parseVaultEventLogSnapshot(
  eventYamls: string[],
): VaultYamlSnapshot {
  const secrets = new Map<string, StoredSecretRecord>()
  const joins = new Map<string, { deviceId: string; publicKey: string }>()
  const auth = new Map<
    string,
    { pk_id: string; secrets_key: string; members_key: string }
  >()
  const members = new Map<string, { pk_id: string; ciphertext: string }>()
  const sentinelShares = new Map<string, StoredSecretRecord>()

  for (const event of sortEventYamls(eventYamls)) {
    for (const operation of event.operations) {
      if (!operation.type) continue
      switch (operation.type) {
        case 'vault-imported':
          for (const secret of ((v) => (v ? v : []))(operation.secrets)) {
            const stored = eventSecretToStored(secret)
            if (stored.kind === EventSecretParseKind.Valid) {
              secrets.set(stored.secret.id, stored.secret)
            }
          }
          break
        case 'epoch-checkpoint':
          for (const secret of ((v) => (v ? v : []))(operation.secrets)) {
            const stored = eventSecretToStored(secret)
            if (stored.kind === EventSecretParseKind.Valid) {
              secrets.set(stored.secret.id, stored.secret)
            }
          }
          break
        case 'secret-created': {
          const stored = eventSecretToStored(operation.secret)
          if (stored.kind === EventSecretParseKind.Valid) {
            secrets.set(stored.secret.id, stored.secret)
          }
          break
        }
        case 'secret-deleted':
          if (operation.secret_id) secrets.delete(operation.secret_id)
          break
        case 'secret-replaced': {
          if (operation.old_id) secrets.delete(operation.old_id)
          const stored = eventSecretToStored(operation.new_secret)
          if (stored.kind === EventSecretParseKind.Valid) {
            secrets.set(stored.secret.id, stored.secret)
          }
          break
        }
        case 'secret-conflict-resolved':
          for (const rejected of ((v) => (v ? v : []))(
            operation.rejected_secret_ids,
          )) {
            secrets.delete(rejected)
          }
          break
        case 'join-requested':
          if (operation.device_id) {
            joins.set(operation.device_id, {
              deviceId: operation.device_id,
              publicKey: ((v) => (v ? v : ''))(operation.encryption_public_key),
            })
          }
          break
        case 'join-approved':
          if (operation.device_id) {
            joins.delete(operation.device_id)
            auth.set(operation.device_id, {
              pk_id: operation.device_id,
              secrets_key: ((v) => (v ? v : ''))(
                operation.secrets_key_ciphertext,
              ),
              members_key: ((v) => (v ? v : ''))(
                operation.members_key_ciphertext,
              ),
            })
            members.set(operation.device_id, {
              pk_id: operation.device_id,
              ciphertext: ((v) => (v ? v : ''))(
                operation.members_key_ciphertext,
              ),
            })
          }
          break
        case 'sentinel-participant-enrolled':
          if (operation.device_id) {
            joins.delete(operation.device_id)
            members.set(operation.device_id, {
              pk_id: operation.device_id,
              ciphertext: '',
            })
          }
          break
        case 'sentinel-shares-issued':
          for (const share of ((v) => (v ? v : []))(operation.shares)) {
            const deviceId = share.device_id?.trim()
            if (!deviceId) continue
            sentinelShares.set(deviceId, {
              id: `sentinel_share:${deviceId}`,
              type: 'secure-note',
              data: ((v) => (v ? v : ''))(share.ciphertext),
            })
          }
          break
        case 'join-denied':
          if (operation.device_id) joins.delete(operation.device_id)
          break
        case 'device-revoked':
          if (operation.device_id) {
            joins.delete(operation.device_id)
            auth.delete(operation.device_id)
            members.delete(operation.device_id)
            sentinelShares.delete(operation.device_id)
          }
          break
        case 'vault-cleared':
          secrets.clear()
          joins.clear()
          break
        default:
          break
      }
    }
  }

  // This is a summary of provider events, never a stored projection.
  const joinEntries = [...joins.values()]
  const raw = stringifyYaml({
    secrets: [...secrets.values()],
    auth: [...auth.values()],
    joins: joinEntries,
    members: [...members.values()],
    sentinel_shares: [...sentinelShares.values()],
  })
  return {
    raw,
    secretIds: [...secrets.keys()],
    authPkIds: [...auth.keys()],
    joinEntries,
    memberPkIds: [...members.keys()],
    sentinelShareCount: sentinelShares.size,
  }
}

export function assertGenesisVaultYaml(snapshot: VaultYamlSnapshot) {
  if (snapshot.authPkIds.length < 1) {
    throw new Error('Expected at least one auth pk_id in genesis vault')
  }
  if (snapshot.memberPkIds.length < 1) {
    throw new Error('Expected at least one members pk_id in genesis vault')
  }
  if (!snapshot.raw.includes('secrets_key:')) {
    throw new Error('Expected secrets_key in auth section')
  }
  if (!snapshot.raw.includes('members_key:')) {
    throw new Error('Expected members_key in auth section')
  }
  if (!snapshot.raw.includes('ciphertext:')) {
    throw new Error('Expected ciphertext in members section')
  }
  if (snapshot.joinEntries.length > 0) {
    throw new Error('Genesis vault should not contain join requests')
  }
  if (snapshot.raw.includes('dek:') || snapshot.raw.includes('dec:')) {
    throw new Error('Vault must not use unsupported dek/dec fields')
  }
}

export async function waitForVaultEventLogSnapshot(
  getEventFileContents: () => string[],
  predicate: (snapshot: VaultYamlSnapshot) => boolean,
  options: { timeoutMs: number; intervalMs: number },
): Promise<VaultYamlSnapshot> {
  const deadline = Date.now() + options.timeoutMs
  let lastError = 'remote event log empty'

  while (Date.now() < deadline) {
    const events = getEventFileContents()
    if (events.length > 0) {
      try {
        const snapshot = parseVaultEventLogSnapshot(events)
        if (predicate(snapshot)) return snapshot
        lastError = `predicate not satisfied (secrets=${snapshot.secretIds.length}, joins=${snapshot.joinEntries.length})`
      } catch (error) {
        lastError =
          error instanceof Error ? error.message : 'invalid remote event log'
      }
    }
    await new Promise((resolve) => setTimeout(resolve, options.intervalMs))
  }

  throw new Error(`Timed out waiting for remote event log: ${lastError}`)
}
