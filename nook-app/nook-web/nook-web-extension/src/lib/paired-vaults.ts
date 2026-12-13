import { Effect, Schema } from 'effect'

/**
 * The vaults this extension is paired with, as the popup lists them. The
 * extension keeps one grant per vault; the default vault leads every list
 * and is where new logins are saved.
 */
export enum PairedVaultsMessageType {
  Query = 'nook:extension-paired-vaults-query',
  SelectDefault = 'nook:extension-default-vault-select',
  RefreshKeyring = 'nook:extension-keyring-vaults-refresh',
}

export type PairedVaultsQueryMessage = {
  readonly type: PairedVaultsMessageType.Query
}
type PairedVaultsQueryMessageFields = {
  readonly type: Schema.Codec<PairedVaultsQueryMessage['type']>
}
const pairedVaultsQueryMessageFields: PairedVaultsQueryMessageFields = {
  type: Schema.Literal(PairedVaultsMessageType.Query),
}
const pairedVaultsQueryMessageSchema = Schema.Struct(
  pairedVaultsQueryMessageFields,
) satisfies Schema.Codec<PairedVaultsQueryMessage>

export type DefaultVaultSelectMessage = {
  readonly type: PairedVaultsMessageType.SelectDefault
  readonly vaultStoreId: string
}
type DefaultVaultSelectMessageFields = {
  readonly type: Schema.Codec<DefaultVaultSelectMessage['type']>
  readonly vaultStoreId: Schema.Codec<string>
}
const defaultVaultSelectMessageFields: DefaultVaultSelectMessageFields = {
  type: Schema.Literal(PairedVaultsMessageType.SelectDefault),
  vaultStoreId: Schema.String,
}
const defaultVaultSelectMessageSchema = Schema.Struct(
  defaultVaultSelectMessageFields,
) satisfies Schema.Codec<DefaultVaultSelectMessage>

/** After an unlock: pair the vaults the unlocked keyring gained since. */
export type KeyringVaultsRefreshMessage = {
  readonly type: PairedVaultsMessageType.RefreshKeyring
  /** The unlocked extension device (its app id). */
  readonly deviceId: string
}
type KeyringVaultsRefreshMessageFields = {
  readonly type: Schema.Codec<KeyringVaultsRefreshMessage['type']>
  readonly deviceId: Schema.Codec<string>
}
const keyringVaultsRefreshMessageFields: KeyringVaultsRefreshMessageFields = {
  type: Schema.Literal(PairedVaultsMessageType.RefreshKeyring),
  deviceId: Schema.String,
}
const keyringVaultsRefreshMessageSchema = Schema.Struct(
  keyringVaultsRefreshMessageFields,
) satisfies Schema.Codec<KeyringVaultsRefreshMessage>

export const pairedVaultsMessages = {
  decodeQuery(message: unknown) {
    return Schema.decodeUnknownEffect(pairedVaultsQueryMessageSchema)(message)
  },
  decodeSelectDefault(message: unknown) {
    return Schema.decodeUnknownEffect(defaultVaultSelectMessageSchema)(message)
  },
  decodeRefreshKeyring(message: unknown) {
    return Schema.decodeUnknownEffect(keyringVaultsRefreshMessageSchema)(
      message,
    )
  },
}

export type PairedVaultSummary = {
  readonly vaultStoreId: string
  readonly vaultName: string
  /** The keyring the vault belongs to. */
  readonly keyringLabel: string
  /** The extension's app key for that keyring: one per keyring. */
  readonly deviceId: string
  /** New logins are saved here, and it leads every list. */
  readonly isDefault: boolean
  readonly fillsPasswords: boolean
  readonly managesPasskeys: boolean
}
type PairedVaultSummaryFields = {
  readonly vaultStoreId: Schema.Codec<string>
  readonly vaultName: Schema.Codec<string>
  readonly keyringLabel: Schema.Codec<string>
  readonly deviceId: Schema.Codec<string>
  readonly isDefault: Schema.Codec<boolean>
  readonly fillsPasswords: Schema.Codec<boolean>
  readonly managesPasskeys: Schema.Codec<boolean>
}
const pairedVaultSummaryFields: PairedVaultSummaryFields = {
  vaultStoreId: Schema.String,
  vaultName: Schema.String,
  keyringLabel: Schema.String,
  deviceId: Schema.String,
  isDefault: Schema.Boolean,
  fillsPasswords: Schema.Boolean,
  managesPasskeys: Schema.Boolean,
}
const pairedVaultSummarySchema = Schema.Struct(
  pairedVaultSummaryFields,
) satisfies Schema.Codec<PairedVaultSummary>

/** A keyring the extension joined, listed even before it has a vault. */
export type PairedKeyringSummary = {
  readonly keyringLabel: string
  /** The extension's app key in the keyring. */
  readonly deviceId: string
}
type PairedKeyringSummaryFields = {
  readonly keyringLabel: Schema.Codec<string>
  readonly deviceId: Schema.Codec<string>
}
const pairedKeyringSummaryFields: PairedKeyringSummaryFields = {
  keyringLabel: Schema.String,
  deviceId: Schema.String,
}
const pairedKeyringSummarySchema = Schema.Struct(
  pairedKeyringSummaryFields,
) satisfies Schema.Codec<PairedKeyringSummary>

type Refusal = { readonly ok: false; readonly reason: string }
type RefusalFields = {
  readonly ok: Schema.Codec<false>
  readonly reason: Schema.Codec<string>
}
const refusalFields: RefusalFields = {
  ok: Schema.Literal(false),
  reason: Schema.String,
}
const refusalSchema = Schema.Struct(
  refusalFields,
) satisfies Schema.Codec<Refusal>

type PairedVaultsListed = {
  readonly ok: true
  readonly keyrings: readonly PairedKeyringSummary[]
  readonly vaults: readonly PairedVaultSummary[]
}
type PairedVaultsListedFields = {
  readonly ok: Schema.Codec<true>
  readonly keyrings: Schema.Codec<readonly PairedKeyringSummary[]>
  readonly vaults: Schema.Codec<readonly PairedVaultSummary[]>
}
const pairedVaultsListedFields: PairedVaultsListedFields = {
  ok: Schema.Literal(true),
  keyrings: Schema.Array(pairedKeyringSummarySchema),
  vaults: Schema.Array(pairedVaultSummarySchema),
}
export type PairedVaultsResponse = PairedVaultsListed | Refusal
const pairedVaultsResponseSchema = Schema.Union([
  Schema.Struct(pairedVaultsListedFields),
  refusalSchema,
]) satisfies Schema.Codec<PairedVaultsResponse>

type KeyringVaultsRefreshed = {
  readonly ok: true
  readonly paired: number
  readonly awaitingGrant: number
}
type KeyringVaultsRefreshedFields = {
  readonly ok: Schema.Codec<true>
  readonly paired: Schema.Codec<number>
  readonly awaitingGrant: Schema.Codec<number>
}
const keyringVaultsRefreshedFields: KeyringVaultsRefreshedFields = {
  ok: Schema.Literal(true),
  paired: Schema.Number,
  awaitingGrant: Schema.Number,
}
export type KeyringVaultsRefreshResponse = KeyringVaultsRefreshed | Refusal
const keyringVaultsRefreshResponseSchema = Schema.Union([
  Schema.Struct(keyringVaultsRefreshedFields),
  refusalSchema,
]) satisfies Schema.Codec<KeyringVaultsRefreshResponse>

type DefaultVaultSelected = { readonly ok: true }
type DefaultVaultSelectedFields = { readonly ok: Schema.Codec<true> }
const defaultVaultSelectedFields: DefaultVaultSelectedFields = {
  ok: Schema.Literal(true),
}
export type DefaultVaultSelectResponse = DefaultVaultSelected | Refusal
const defaultVaultSelectResponseSchema = Schema.Union([
  Schema.Struct(defaultVaultSelectedFields),
  refusalSchema,
]) satisfies Schema.Codec<DefaultVaultSelectResponse>

/** Paired vaults under one keyring, as the popup lists them. */
export type PairedVaultGroup = {
  readonly keyringLabel: string
  /** The extension's app key for the keyring. */
  readonly deviceId: string
  readonly vaults: readonly PairedVaultSummary[]
}

/** The keyrings the extension joined and the vaults it paired in them. */
export type PairedConnections = {
  readonly keyrings: readonly PairedKeyringSummary[]
  readonly vaults: readonly PairedVaultSummary[]
}

/**
 * Group paired vaults by keyring, keeping list order (so the default
 * vault's keyring comes first). A joined keyring with no vault yet is a
 * group of its own with no vaults, after the ones that have vaults.
 */
export function pairedVaultGroups({
  keyrings,
  vaults,
}: PairedConnections): PairedVaultGroup[] {
  type GrowingGroup = {
    keyringLabel: string
    deviceId: string
    vaults: PairedVaultSummary[]
  }
  const groups: GrowingGroup[] = []
  for (const vault of vaults) {
    const group = groups.find(
      (candidate) =>
        candidate.keyringLabel === vault.keyringLabel &&
        candidate.deviceId === vault.deviceId,
    )
    if (group) {
      group.vaults.push(vault)
      continue
    }
    const started: GrowingGroup = {
      keyringLabel: vault.keyringLabel,
      deviceId: vault.deviceId,
      vaults: [vault],
    }
    groups.push(started)
  }
  for (const keyring of keyrings) {
    if (groups.some((group) => group.deviceId === keyring.deviceId)) continue
    const empty: GrowingGroup = {
      keyringLabel: keyring.keyringLabel,
      deviceId: keyring.deviceId,
      vaults: [],
    }
    groups.push(empty)
  }
  return groups
}

export enum PairedVaultsLoadKind {
  Ready = 'ready',
  Unavailable = 'unavailable',
}

export type PairedVaultsLoad =
  | {
      readonly kind: PairedVaultsLoadKind.Ready
      readonly connections: PairedConnections
    }
  | { readonly kind: PairedVaultsLoadKind.Unavailable }

type PairedVaultsClientArgs = { readonly browser: typeof globalThis }

/** The popup's view of the paired vaults, through the service worker. */
export class PairedVaultsClient {
  constructor(private readonly args: PairedVaultsClientArgs) {}

  list(): Promise<PairedVaultsLoad> {
    const message: PairedVaultsQueryMessage = {
      type: PairedVaultsMessageType.Query,
    }
    return new Promise((resolve) => {
      this.args.browser.chrome.runtime.sendMessage(
        message,
        (response: unknown) => {
          const unavailable: PairedVaultsLoad = {
            kind: PairedVaultsLoadKind.Unavailable,
          }
          if (this.args.browser.chrome.runtime.lastError) {
            resolve(unavailable)
            return
          }
          const decoded = Effect.runSync(
            Effect.result(
              Schema.decodeUnknownEffect(pairedVaultsResponseSchema)(response),
            ),
          )
          if (decoded._tag === 'Failure' || !decoded.success.ok) {
            resolve(unavailable)
            return
          }
          const ready: PairedVaultsLoad = {
            kind: PairedVaultsLoadKind.Ready,
            connections: {
              keyrings: decoded.success.keyrings,
              vaults: decoded.success.vaults,
            },
          }
          resolve(ready)
        },
      )
    })
  }

  /** Pair the vaults the unlocked keyring gained; the outcome, or the
   * refusal when the refresh failed. */
  refreshKeyring(deviceId: string): Promise<KeyringVaultsRefreshResponse> {
    const message: KeyringVaultsRefreshMessage = {
      type: PairedVaultsMessageType.RefreshKeyring,
      deviceId,
    }
    return new Promise((resolve) => {
      this.args.browser.chrome.runtime.sendMessage(
        message,
        (response: unknown) => {
          const failed: KeyringVaultsRefreshResponse = {
            ok: false,
            reason: 'keyring-refresh-unavailable',
          }
          if (this.args.browser.chrome.runtime.lastError) {
            resolve(failed)
            return
          }
          const decoded = Effect.runSync(
            Effect.result(
              Schema.decodeUnknownEffect(keyringVaultsRefreshResponseSchema)(
                response,
              ),
            ),
          )
          resolve(decoded._tag === 'Success' ? decoded.success : failed)
        },
      )
    })
  }

  makeDefault(vaultStoreId: string): Promise<boolean> {
    const message: DefaultVaultSelectMessage = {
      type: PairedVaultsMessageType.SelectDefault,
      vaultStoreId,
    }
    return new Promise((resolve) => {
      this.args.browser.chrome.runtime.sendMessage(
        message,
        (response: unknown) => {
          if (this.args.browser.chrome.runtime.lastError) {
            resolve(false)
            return
          }
          const decoded = Effect.runSync(
            Effect.result(
              Schema.decodeUnknownEffect(defaultVaultSelectResponseSchema)(
                response,
              ),
            ),
          )
          resolve(decoded._tag === 'Success' && decoded.success.ok)
        },
      )
    })
  }
}

const pairedVaultsClientArgs: PairedVaultsClientArgs = { browser: globalThis }
export const pairedVaultsClient = new PairedVaultsClient(pairedVaultsClientArgs)
