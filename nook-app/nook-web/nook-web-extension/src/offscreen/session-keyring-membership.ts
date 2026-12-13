import { err, ok, type Result } from 'neverthrow'
import {
  decode_storage_providers,
  provider_wasm_args,
  type KeyringControlStanding,
  type NookKeyringConnectionStart,
  type NookPairedVaults,
  type NookVaultManager,
} from '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import {
  SessionOperationFailure,
  SessionOperationFailureKind,
} from '../lib/session-operation-queue'
import { ProviderCredentialBuffer } from '../lib/provider-credential-staging'
import type { ExtensionSessionMessageType } from '../lib/extension-session-message-type'
import type { ExtensionSessionRequest } from './session-request-adapter'

type RefreshKeyringVaultsRequest = Extract<
  ExtensionSessionRequest,
  { type: typeof ExtensionSessionMessageType.RefreshKeyringVaults }
>
type BeginKeyringConnectionRequest = Extract<
  ExtensionSessionRequest,
  { type: typeof ExtensionSessionMessageType.BeginKeyringConnection }
>
type ActivateKeyringRequest = Extract<
  ExtensionSessionRequest,
  { type: typeof ExtensionSessionMessageType.ActivateKeyring }
>

export type ExtensionMembershipManager = Pick<
  NookVaultManager,
  | 'load_auth_providers_snapshot'
  | 'keyring_control_snapshot'
  | 'keyring_replication_providers'
  | 'sync_keyring_log_with_provider'
  | 'keyring_vault_pairing_plan'
  | 'begin_keyring_connection'
  | 'cancel_local_keyring_creation'
  | 'activate_local_keyring_for_app_id'
>

/** The unlocked keyring's vaults the extension still has to pair. Ids of
 * the keyring's sync providers only: no credential leaves the session. */
export type RefreshKeyringVaultsResponse = {
  readonly ok: true
  readonly standing: KeyringControlStanding
  readonly keyringLabel: string
  readonly toPair: string[]
  readonly awaitingGrant: string[]
  readonly mountProviderIds: string[]
}

export type BeginKeyringConnectionResponse = {
  readonly ok: true
  readonly start: NookKeyringConnectionStart
}

/** Each reply names what happened, so the session's inferred response
 * union keeps every richer reply instead of reducing them to `ok`. */
export type KeyringConnectionCancelled = {
  readonly ok: true
  readonly keyringConnection: 'cancelled'
}

export type KeyringActivated = {
  readonly ok: true
  readonly activatedAppId: string
}

export type RefreshExtensionKeyringVaultsRequest = {
  readonly manager: ExtensionMembershipManager
  readonly message: RefreshKeyringVaultsRequest
}

export type BeginExtensionKeyringConnectionRequest = {
  readonly manager: ExtensionMembershipManager
  readonly message: BeginKeyringConnectionRequest
}

export type ActivateExtensionKeyringRequest = {
  readonly manager: ExtensionMembershipManager
  readonly message: ActivateKeyringRequest
}

const failed = (): SessionOperationFailure =>
  new SessionOperationFailure(SessionOperationFailureKind.Failed)

/**
 * Bring the unlocked keyring's log up to date from every sync provider it
 * replicates through, then list the vaults the extension does not pair yet
 * and the providers the extension can open vaults through: a local folder
 * belongs to the web app's origin, so the extension reads none.
 * An installation that never joined a keyring has nothing to sync. A
 * provider that fails ends the refresh with that failure.
 */
export async function refreshExtensionKeyringVaults({
  manager,
  message,
}: RefreshExtensionKeyringVaultsRequest): Promise<
  Result<RefreshKeyringVaultsResponse, SessionOperationFailure>
> {
  try {
    const providers = await manager.load_auth_providers_snapshot()
    const keyring = await manager.keyring_control_snapshot(providers)
    const mounts =
      keyring.standing === 'notReplicated'
        ? []
        : decode_storage_providers(
            await manager.keyring_replication_providers(providers),
          ).providers
    try {
      for (const mount of mounts) {
        await manager.sync_keyring_log_with_provider(provider_wasm_args(mount))
      }
      const paired: NookPairedVaults = {
        storeIds: message.payload.pairedVaultStoreIds,
      }
      const plan = await manager.keyring_vault_pairing_plan(providers, paired)
      // The extension opens vaults only through these.
      const readable = mounts.filter(
        (mount) => mount.provider.type !== 'local-folder',
      )
      if (plan.toPair.length > 0 && readable.length === 0) {
        console.error('Extension keyring has vaults to pair but no provider')
        return err(failed())
      }
      const response: RefreshKeyringVaultsResponse = {
        ok: true,
        standing: plan.standing,
        keyringLabel: plan.keyringLabel,
        toPair: plan.toPair,
        awaitingGrant: plan.awaitingGrant,
        mountProviderIds: readable.map((mount) => mount.id),
      }
      return ok(response)
    } finally {
      new ProviderCredentialBuffer(mounts).clear()
    }
  } catch (failure) {
    console.error(
      'Extension could not refresh its keyring',
      failure instanceof Error ? failure.message : '',
    )
    return err(failed())
  }
}

/**
 * Start connecting one more keyring. Rust decides whether the unlocked
 * app key joins it or a new local keyring is staged, whose passkey
 * setup then creates the app key the approval is sealed to.
 */
export async function beginExtensionKeyringConnection({
  manager,
  message,
}: BeginExtensionKeyringConnectionRequest): Promise<
  Result<BeginKeyringConnectionResponse, SessionOperationFailure>
> {
  try {
    const start = await manager.begin_keyring_connection(message.payload.label)
    const response: BeginKeyringConnectionResponse = { ok: true, start }
    return ok(response)
  } catch (failure) {
    console.error(
      'Extension could not start a keyring connection',
      failure instanceof Error ? failure.message : '',
    )
    return err(failed())
  }
}

/** Drop a staged keyring whose key setup the person left. */
export function cancelExtensionKeyringConnection(
  manager: ExtensionMembershipManager,
): Result<KeyringConnectionCancelled, SessionOperationFailure> {
  manager.cancel_local_keyring_creation()
  const response: KeyringConnectionCancelled = {
    ok: true,
    keyringConnection: 'cancelled',
  }
  return ok(response)
}

/** Use another keyring of this extension; it opens with its own unlock. */
export async function activateExtensionKeyring({
  manager,
  message,
}: ActivateExtensionKeyringRequest): Promise<
  Result<KeyringActivated, SessionOperationFailure>
> {
  try {
    await manager.activate_local_keyring_for_app_id(message.payload.appId)
    const response: KeyringActivated = {
      ok: true,
      activatedAppId: message.payload.appId,
    }
    return ok(response)
  } catch (failure) {
    console.error(
      'Extension could not switch keyring',
      failure instanceof Error ? failure.message : '',
    )
    return err(failed())
  }
}
