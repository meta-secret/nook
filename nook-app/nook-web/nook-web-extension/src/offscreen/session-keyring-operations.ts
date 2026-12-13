import { err, ok, type Result } from 'neverthrow'
import {
  decode_storage_providers,
  list_local_vaults,
  NookExternalEventLogRecords,
  provider_wasm_args,
  type EventLogStorageRecord,
  type NookSecretPage,
  type NookVaultManager,
  type NookStorageConnection,
} from '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import {
  SessionOperationFailure,
  SessionOperationFailureKind,
} from '../lib/session-operation-queue'
import { ProviderCredentialBuffer } from '../lib/provider-credential-staging'
import type { ExtensionSessionMessageType } from '../lib/extension-session-message-type'
import type { ExtensionSessionRequest } from './session-request-adapter'

type JoinKeyringRequest = Extract<
  ExtensionSessionRequest,
  { type: typeof ExtensionSessionMessageType.JoinKeyring }
>
type ConnectKeyringVaultRequest = Extract<
  ExtensionSessionRequest,
  { type: typeof ExtensionSessionMessageType.ConnectKeyringVault }
>

export type ExtensionKeyringManager = Pick<
  NookVaultManager,
  | 'load_auth_providers_snapshot'
  | 'join_keyring_from_log'
  | 'keyring_control_snapshot'
  | 'connect_keyring_vault'
  | 'connect_keyring_vault_from_records'
  | 'export_event_log_records_js'
>

/** One vault of the joined keyring, as the extension pairs it. */
export type ExtensionKeyringVault = {
  readonly storeId: string
}

export type JoinKeyringResponse = {
  readonly ok: true
  readonly keyringId: string
  readonly keyringLabel: string
  readonly vaults: ExtensionKeyringVault[]
}

/** The keyring join failed; the reason is the domain message, with no key
 * material, so the extension can say why. */
export type JoinKeyringRefusal = {
  readonly ok: false
  readonly reason: string
}

export type ConnectKeyringVaultResponse = {
  readonly ok: true
  readonly vaultName: string
  readonly eventLogRecords: EventLogStorageRecord[]
}

type KeyringMountRequest = {
  readonly manager: ExtensionKeyringManager
  readonly mountProviderId: string
}

export type JoinExtensionKeyringRequest = {
  readonly manager: ExtensionKeyringManager
  readonly message: JoinKeyringRequest
}

export type ConnectExtensionKeyringVaultRequest = {
  readonly manager: ExtensionKeyringManager
  readonly message: ConnectKeyringVaultRequest
}

const failed = (): SessionOperationFailure =>
  new SessionOperationFailure(SessionOperationFailureKind.Failed)

/** The session's own sealed provider the keyring is reached through. */
async function mountArgs({
  manager,
  mountProviderId,
}: KeyringMountRequest): Promise<
  Result<NookStorageConnection, SessionOperationFailure>
> {
  const providers = decode_storage_providers(
    await manager.load_auth_providers_snapshot(),
  ).providers
  try {
    const mount = providers.find((provider) => provider.id === mountProviderId)
    if (!mount) return err(failed())
    return ok(provider_wasm_args(mount))
  } finally {
    new ProviderCredentialBuffer(providers).clear()
  }
}

/**
 * Join the keyring from the log carried in the approval. The web app has
 * already added the extension's app key as a member. Return the vaults that
 * the extension can open with its key.
 */
export async function joinExtensionKeyring({
  manager,
  message,
}: JoinExtensionKeyringRequest): Promise<
  Result<JoinKeyringResponse | JoinKeyringRefusal, SessionOperationFailure>
> {
  const { keyringId, memberLabel, keyringEvents } = message.payload
  try {
    await manager.join_keyring_from_log(keyringId, memberLabel, keyringEvents)
    const snapshot = await manager.keyring_control_snapshot(
      await manager.load_auth_providers_snapshot(),
    )
    const response: JoinKeyringResponse = {
      ok: true,
      keyringId: snapshot.keyringId,
      keyringLabel: snapshot.keyringLabel,
      vaults: snapshot.vaults.map((vault): ExtensionKeyringVault => ({
        storeId: vault.storeId,
      })),
    }
    return ok(response)
  } catch (failure) {
    const refusal: JoinKeyringRefusal = {
      ok: false,
      reason: failure instanceof Error ? failure.message : '',
    }
    return ok(refusal)
  }
}

/** Open the vault from where its source says, with the keyring's key. */
async function openKeyringVault({
  manager,
  message,
}: ConnectExtensionKeyringVaultRequest): Promise<
  Result<NookSecretPage, SessionOperationFailure>
> {
  const { vaultStoreId, source } = message.payload
  switch (source.kind) {
    case 'records':
      return ok(
        await manager.connect_keyring_vault_from_records(
          vaultStoreId,
          NookExternalEventLogRecords.from_array(source.eventLogRecords),
          1,
        ),
      )
    case 'mount': {
      const mountRequest: KeyringMountRequest = {
        manager,
        mountProviderId: source.mountProviderId,
      }
      const args = await mountArgs(mountRequest)
      if (args.isErr()) return err(args.error)
      return ok(
        await manager.connect_keyring_vault(args.value, vaultStoreId, 1),
      )
    }
  }
}

/**
 * Open one vault of the joined keyring with the key the keyring grants
 * this app, from the records the web app handed over or a keyring sync
 * provider, enroll in it, and hand back its event log, which the extension
 * imports like an approved vault's.
 */
export async function connectExtensionKeyringVault({
  manager,
  message,
}: ConnectExtensionKeyringVaultRequest): Promise<
  Result<ConnectKeyringVaultResponse, SessionOperationFailure>
> {
  const { vaultStoreId } = message.payload
  try {
    const opening: ConnectExtensionKeyringVaultRequest = { manager, message }
    const page = await openKeyringVault(opening)
    if (page.isErr()) return err(page.error)
    page.value.free()
    const records = await manager.export_event_log_records_js()
    let eventLogRecords: EventLogStorageRecord[]
    try {
      eventLogRecords = records.to_array()
    } finally {
      records.free()
    }
    let vaultName = ''
    for (const entry of await list_local_vaults()) {
      if (entry.storeId === vaultStoreId) vaultName = entry.display_label('')
      entry.free()
    }
    const response: ConnectKeyringVaultResponse = {
      ok: true,
      vaultName,
      eventLogRecords,
    }
    return ok(response)
  } catch (failure) {
    console.error(
      'Extension could not open a keyring vault',
      failure instanceof Error ? failure.message : '',
    )
    return err(failed())
  }
}
