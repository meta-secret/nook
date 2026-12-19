import { pendingDevicePassphrase } from './extension-device-passphrase'
import { LoginSaveSessionOperations } from './session-login-save-operations'
import { FocusedLoginRevealOperation } from './session-focused-login-reveal'
import {
  PersonalFillRevealOperation,
  PersonalRecordsListOperation,
} from './session-personal-fill-operations'
import { SessionVaultEventLogExport } from './session-vault-event-log-export'
import { Effect } from 'effect'
import {
  ExtensionPasskeySetup,
  type ExtensionPasskeySetupRequest,
} from './extension-passkey-setup'
import { DeviceProtectionSessionFailure } from '../lib/passkey-ceremony-error'
import { err, ok, type Result } from 'neverthrow'
import {
  SessionOperationFailure,
  SessionOperationFailureKind,
} from '../lib/session-operation-queue'
import {
  DeviceMode,
  DeviceProtectionStatus,
  NookExternalEventLogRecords,
  NookSecretTypeFilter,
  NookVaultManager,
} from '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import type initNookWasm from '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import {
  classify_extension_grant_authority,
  type ExtensionGrantAuthorityRequest,
} from '../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm'
import { handleAuthenticatorEnrollmentMessage } from './authenticator-enrollment-session'
import { ExtensionSessionMessageType } from './session-message-dispatch'
import { type ExtensionSessionRequest } from './session-request-adapter'
import { pendingLoginSaveOfferStore } from './login-save-offers'
import {
  flushPasskeyEventToProviders,
  type ActivatedExtensionKeyringOperation,
  importExtensionVault,
  type ImportExtensionVaultArgs,
  openPasskeyVault,
  type ExtensionVaultGrant,
  ActivatedExtensionKeyringLifecycle,
} from './session-vault-operations'
import { PasskeyBrowserBytes } from './session-key-material'
import {
  connectExtensionKeyringVault,
  joinExtensionKeyring,
} from './session-keyring-operations'
import {
  activateExtensionKeyring,
  beginExtensionKeyringConnection,
  cancelExtensionKeyringConnection,
  refreshExtensionKeyringVaults,
} from './session-keyring-membership'
import { extensionVaultGrant } from './session-vault-grant'
import {
  type WebsitePasskeyOperationArgs,
  sessionWebsitePasskeys,
} from './session-website-passkey-operations'

export type DeviceResult = {
  deviceId: string
  devicePublicKey: string
  deviceSigningPublicKey: string
}

type PasskeySetup = {
  userHandle: number[]
  prfInput: number[]
}

type PasskeyUnlockMaterial = {
  credentialId: number[]
  prfInput: number[]
}

type SessionAcknowledgement = { readonly ok: true }
type SessionStatusResponse =
  | {
      readonly ok: true
      readonly status: DeviceProtectionStatus.Unlocked
      readonly device: DeviceResult
    }
  | {
      readonly ok: true
      readonly status: Exclude<
        DeviceProtectionStatus,
        DeviceProtectionStatus.Unlocked
      >
    }
type DevicePassphraseSetupResponse = {
  readonly ok: true
  readonly words: string
}
type PasskeySetupResponse = {
  readonly ok: true
  readonly setup: PasskeySetup
}
type ExtensionPasskeySetupResultProjection = {
  readonly onFailure: (
    failure: DeviceProtectionSessionFailure,
  ) => Result<DeviceActivationResponse, SessionOperationFailure>
  readonly onSuccess: (
    device: DeviceResult,
  ) => Result<DeviceActivationResponse, SessionOperationFailure>
}

type DeviceActivationResponse = {
  readonly ok: true
  readonly device: DeviceResult
}
type PasskeyUnlockOptionsResponse = {
  readonly ok: true
  readonly material: PasskeyUnlockMaterial
}
type WebsitePasskeyAccountListResponse = {
  readonly ok: true
  readonly accounts: ReadonlyArray<{
    readonly credentialId: string
    readonly userName: string
    readonly userDisplayName: string
  }>
}
type VaultSummaryResponse = {
  readonly ok: true
  readonly secretCount: number
}
type WebsiteLoginAccountListResponse = {
  readonly ok: true
  readonly accounts: ReadonlyArray<{
    readonly secretId: string
    readonly username: string
    readonly websiteUrl: string
    readonly websiteHost: string
  }>
}
type WebsiteSiteSecretListResponse = {
  readonly ok: true
  readonly matches: Awaited<
    ReturnType<NookVaultManager['list_website_site_secrets']>
  >
}
type WebsiteLoginRevealResponse = {
  readonly ok: true
  readonly username: string
  readonly password: string
}
type AuthenticatorAccountListResponse = {
  readonly ok: true
  readonly accounts: ReadonlyArray<{
    readonly secretId: string
    readonly issuer: string
    readonly account: string
  }>
}
type AuthenticatorCodeResponse = {
  readonly ok: true
  readonly code: string
  readonly expiresAt: number
}

export type SessionOperationContext = {
  ensureWasm: () => ReturnType<typeof initNookWasm>
  getManager: () => Promise<NookVaultManager>
  activateSession: () => Promise<DeviceResult>
  deviceResult: (activeManager: NookVaultManager) => Promise<DeviceResult>
  resetOperations: (error: SessionOperationFailure) => void
}

export type HandleSessionMessageArgs = {
  message: ExtensionSessionRequest
  context: SessionOperationContext
}

type ClassifySessionGrantAuthorityArgs = {
  manager: Pick<NookVaultManager, 'active_extension_vault_scope'>
  payload: Extract<
    ExtensionSessionRequest,
    {
      type: typeof ExtensionSessionMessageType.ClassifyGrantAuthority
    }
  >['payload']
}

export function classifySessionGrantAuthority({
  manager,
  payload,
}: ClassifySessionGrantAuthorityArgs) {
  const request: ExtensionGrantAuthorityRequest = {
    stored_json: payload.stored_json,
    vault_store_id: payload.vault_store_id,
    active_vault: manager.active_extension_vault_scope(),
  }
  return classify_extension_grant_authority(request)
}

export async function handleSessionMessage({
  message,
  context,
}: HandleSessionMessageArgs) {
  try {
    const { ensureWasm, getManager, activateSession, deviceResult } = context
    switch (message.type) {
      case ExtensionSessionMessageType.ClassifyGrantAuthority: {
        const args: ClassifySessionGrantAuthorityArgs = {
          manager: await getManager(),
          payload: message.payload,
        }
        return ok(classifySessionGrantAuthority(args))
      }
      case ExtensionSessionMessageType.ExportVaultEventLog: {
        const request: ConstructorParameters<
          typeof SessionVaultEventLogExport
        >[0] = { manager: await getManager(), payload: message.payload }
        const operation = new SessionVaultEventLogExport(request)
        return ok(await Effect.runPromise(operation.run()))
      }
      case ExtensionSessionMessageType.Reset: {
        pendingDevicePassphrase.cancel()
        pendingLoginSaveOfferStore.clearAll()
        sessionWebsitePasskeys.clearWebsitePasskeyRequests()
        context.resetOperations(
          new SessionOperationFailure(SessionOperationFailureKind.Closed),
        )
        const activeManager = await getManager()
        activeManager.reset_vault_session()
        const response: SessionAcknowledgement = { ok: true }
        return ok(response)
      }
      case ExtensionSessionMessageType.Status: {
        const activeManager = await getManager()
        const status = await activeManager.device_protection_status()
        const response: SessionStatusResponse =
          status === DeviceProtectionStatus.Unlocked
            ? {
                ok: true,
                status,
                device: await deviceResult(activeManager),
              }
            : { ok: true, status }
        return ok(response)
      }
      case ExtensionSessionMessageType.BeginDevicePassphraseSetup: {
        const words = await pendingDevicePassphrase.begin(await getManager())
        const response: DevicePassphraseSetupResponse = {
          ok: true,
          words,
        }
        return ok(response)
      }
      case ExtensionSessionMessageType.CancelDevicePassphraseSetup: {
        pendingDevicePassphrase.cancel()
        const response: SessionAcknowledgement = { ok: true }
        return ok(response)
      }
      case ExtensionSessionMessageType.FinishDevicePassphraseSetup:
      case ExtensionSessionMessageType.UnlockDevicePassphrase: {
        const manager = await getManager()
        switch (message.type) {
          case ExtensionSessionMessageType.FinishDevicePassphraseSetup:
            await manager.setup_device_protection_with_device_passphrase(
              pendingDevicePassphrase.take(),
              message.payload.pin,
            )
            break
          case ExtensionSessionMessageType.UnlockDevicePassphrase:
            await manager.unlock_device_protection_with_device_passphrase(
              message.payload.pin,
            )
            break
        }
        const response: DeviceActivationResponse = {
          ok: true,
          device: await activateSession(),
        }
        return ok(response)
      }
      case ExtensionSessionMessageType.BeginPasskeySetup: {
        pendingDevicePassphrase.cancel()
        const activeManager = await getManager()
        const setup = await activeManager.begin_device_protection()
        const userHandle = setup.userHandle
        const prfInput = setup.prfInput
        setup.free()
        const response: PasskeySetupResponse = {
          ok: true,
          setup: {
            userHandle: PasskeyBrowserBytes.toWire(userHandle),
            prfInput: PasskeyBrowserBytes.toWire(prfInput),
          } satisfies PasskeySetup,
        }
        return ok(response)
      }
      case ExtensionSessionMessageType.FinishPasskeySetup: {
        const payload = message.payload
        const deviceMode = payload.deviceMode as DeviceMode
        if (
          deviceMode !== DeviceMode.Standard &&
          deviceMode !== DeviceMode.AntiHacker
        ) {
          return err(
            new SessionOperationFailure(
              SessionOperationFailureKind.InvalidRequest,
            ),
          )
        }
        const setupRequest: ExtensionPasskeySetupRequest = { payload, context }
        const projection: ExtensionPasskeySetupResultProjection = {
          onFailure: (failure) => err(failure),
          onSuccess: (device) => {
            const response: DeviceActivationResponse = { ok: true, device }
            return ok(response)
          },
        }
        return Effect.runPromise(
          new ExtensionPasskeySetup(setupRequest)
            .run()
            .pipe(Effect.match(projection)),
        )
      }
      case ExtensionSessionMessageType.RecoverPasskey: {
        pendingDevicePassphrase.cancel()
        const payload = message.payload
        const activeManager = await getManager()
        const credentialId = PasskeyBrowserBytes.fromWire(payload.credentialId)
        const userHandle = PasskeyBrowserBytes.fromWire(payload.userHandle)
        const prfOutput = PasskeyBrowserBytes.fromWire(payload.prfOutput)
        try {
          // The picker supplies an existing credential to a fresh extension.
          // Its local key must be independent of the device that registered it.
          await activeManager.setup_invited_device_with_passkey_material(
            credentialId,
            userHandle,
            prfOutput,
          )
        } finally {
          credentialId.fill(0)
          userHandle.fill(0)
          prfOutput.fill(0)
        }
        const response: DeviceActivationResponse = {
          ok: true,
          device: await activateSession(),
        }
        return ok(response)
      }
      case ExtensionSessionMessageType.UnlockOptions: {
        const options = await (await getManager()).passkey_unlock_options()
        try {
          const response: PasskeyUnlockOptionsResponse = {
            ok: true,
            material: {
              credentialId: PasskeyBrowserBytes.toWire(options.credentialId),
              prfInput: PasskeyBrowserBytes.toWire(options.prfInput),
            } satisfies PasskeyUnlockMaterial,
          }
          return ok(response)
        } finally {
          options.free()
        }
      }
      case ExtensionSessionMessageType.UnlockPasskey: {
        const prfOutput = PasskeyBrowserBytes.fromWire(
          message.payload.prfOutput,
        )
        try {
          await (await getManager()).unlock_device_identity(prfOutput)
        } finally {
          prfOutput.fill(0)
        }
        const response: DeviceActivationResponse = {
          ok: true,
          device: await activateSession(),
        }
        return ok(response)
      }
      case ExtensionSessionMessageType.ImportVault: {
        const activeManager = await getManager()
        const importArgs: ImportExtensionVaultArgs = {
          activeManager,
          message,
        }
        return importExtensionVault(importArgs)
      }
      case ExtensionSessionMessageType.JoinKeyring: {
        const joinRequest: Parameters<typeof joinExtensionKeyring>[0] = {
          manager: await getManager(),
          message,
        }
        return joinExtensionKeyring(joinRequest)
      }
      case ExtensionSessionMessageType.ConnectKeyringVault: {
        const connectRequest: Parameters<
          typeof connectExtensionKeyringVault
        >[0] = { manager: await getManager(), message }
        return connectExtensionKeyringVault(connectRequest)
      }
      case ExtensionSessionMessageType.RefreshKeyringVaults: {
        const refreshRequest: Parameters<
          typeof refreshExtensionKeyringVaults
        >[0] = { manager: await getManager(), message }
        return refreshExtensionKeyringVaults(refreshRequest)
      }
      case ExtensionSessionMessageType.BeginKeyringConnection: {
        pendingDevicePassphrase.cancel()
        const beginRequest: Parameters<
          typeof beginExtensionKeyringConnection
        >[0] = { manager: await getManager(), message }
        return beginExtensionKeyringConnection(beginRequest)
      }
      case ExtensionSessionMessageType.CancelKeyringConnection:
        pendingDevicePassphrase.cancel()
        return cancelExtensionKeyringConnection(await getManager())
      case ExtensionSessionMessageType.ActivateKeyring: {
        pendingDevicePassphrase.cancel()
        const activateRequest: Parameters<typeof activateExtensionKeyring>[0] =
          { manager: await getManager(), message }
        const activated = await activateExtensionKeyring(activateRequest)
        // The other keyring starts locked: queued work of this one ends.
        if (activated.isOk())
          context.resetOperations(
            new SessionOperationFailure(SessionOperationFailureKind.Locked),
          )
        return activated
      }
      case ExtensionSessionMessageType.UpdateVault: {
        const payload = message.payload
        const grant = extensionVaultGrant(payload)
        if (!Array.isArray(payload.eventLogRecords)) {
          return err(
            new SessionOperationFailure(
              SessionOperationFailureKind.InvalidRequest,
            ),
          )
        }
        const recordValues = NookExternalEventLogRecords.from_array(
          payload.eventLogRecords,
        )
        const activeManager = await getManager()
        const operation = async () => {
          try {
            const statusValue =
              await activeManager.import_extension_event_log_records_js(
                grant.vaultStoreId,
                grant.deviceId,
                grant.devicePublicKey,
                grant.deviceSigningPublicKey,
                recordValues,
              )
            const status = statusValue.to_object()
            statusValue.free()
            type VaultUpdateResponse = {
              readonly ok: true
              readonly status: typeof status
            }
            const response: VaultUpdateResponse = { ok: true, status }
            return ok(response)
          } catch {
            return err(
              new SessionOperationFailure(SessionOperationFailureKind.Failed),
            )
          }
        }
        const activationArgs: ActivatedExtensionKeyringOperation<
          Awaited<ReturnType<typeof operation>>
        > = {
          activeManager,
          deviceId: grant.deviceId,
          operation,
        }
        return new ActivatedExtensionKeyringLifecycle(activationArgs).run()
      }
      case ExtensionSessionMessageType.VaultSummary: {
        const payload = message.payload
        const grant: ExtensionVaultGrant = {
          vaultStoreId: payload.vaultStoreId,
          deviceId: payload.appId,
          devicePublicKey: payload.appPublicKey,
          deviceSigningPublicKey: payload.appSigningPublicKey,
        }
        const activeManager = await getManager()
        const openArgs: Parameters<typeof openPasskeyVault>[0] = {
          activeManager,
          grant,
        }
        const admission = await openPasskeyVault(openArgs)
        if (admission.isErr()) return err(admission.error)
        const page = activeManager.query_secret_page_js(
          '',
          NookSecretTypeFilter.All,
          0,
          1,
        )
        try {
          const response: VaultSummaryResponse = {
            ok: true,
            secretCount: page.total,
          }
          return ok(response)
        } finally {
          page.free()
        }
      }
      case ExtensionSessionMessageType.ListPasskeys: {
        const payload = message.payload
        const grant = extensionVaultGrant(payload)
        if (
          typeof payload.rpId !== 'string' ||
          typeof payload.origin !== 'string'
        ) {
          return err(
            new SessionOperationFailure(
              SessionOperationFailureKind.InvalidRequest,
            ),
          )
        }
        const activeManager = await getManager()
        const nookTypedArgs0_0: Parameters<typeof openPasskeyVault>[0] = {
          activeManager,
          grant,
        }
        const admission0 = await openPasskeyVault(nookTypedArgs0_0)
        if (admission0.isErr()) return err(admission0.error)
        const accounts = await activeManager.list_website_passkey_accounts(
          payload.rpId,
          payload.origin,
        )
        try {
          const response: WebsitePasskeyAccountListResponse = {
            ok: true,
            accounts: accounts.map((account) => ({
              credentialId: account.credentialId,
              userName: account.userName,
              userDisplayName: account.userDisplayName,
            })),
          }
          return ok(response)
        } finally {
          accounts.forEach((account) => account.free())
        }
      }
      case ExtensionSessionMessageType.ListLogins: {
        const payload = message.payload
        const grant = extensionVaultGrant(payload)
        if (typeof payload.origin !== 'string') {
          return err(
            new SessionOperationFailure(
              SessionOperationFailureKind.InvalidRequest,
            ),
          )
        }
        const activeManager = await getManager()
        const nookTypedArgs0_1: Parameters<typeof openPasskeyVault>[0] = {
          activeManager,
          grant,
        }
        const admission1 = await openPasskeyVault(nookTypedArgs0_1)
        if (admission1.isErr()) return err(admission1.error)
        const accounts = await activeManager.list_website_login_accounts(
          payload.origin,
        )
        try {
          const response: WebsiteLoginAccountListResponse = {
            ok: true,
            accounts: accounts.map((account) => ({
              secretId: account.secretId,
              username: account.username,
              websiteUrl: account.websiteUrl,
              websiteHost: account.websiteHost,
            })),
          }
          return ok(response)
        } finally {
          accounts.forEach((account) => account.free())
        }
      }
      case ExtensionSessionMessageType.ListSiteSecrets: {
        const payload = message.payload
        const grant = extensionVaultGrant(payload)
        if (typeof payload.origin !== 'string') {
          return err(
            new SessionOperationFailure(
              SessionOperationFailureKind.InvalidRequest,
            ),
          )
        }
        const activeManager = await getManager()
        const siteSecretsVault: Parameters<typeof openPasskeyVault>[0] = {
          activeManager,
          grant,
        }
        const siteSecretsAdmission = await openPasskeyVault(siteSecretsVault)
        if (siteSecretsAdmission.isErr()) return err(siteSecretsAdmission.error)
        // Rust matched every site-bound kind and projected display fields only.
        const matches = await activeManager.list_website_site_secrets(
          payload.origin,
        )
        const response: WebsiteSiteSecretListResponse = { ok: true, matches }
        return ok(response)
      }
      case ExtensionSessionMessageType.RevealFocusedLogin: {
        const request: ConstructorParameters<
          typeof FocusedLoginRevealOperation
        >[0] = {
          message,
          getManager,
        }
        return new FocusedLoginRevealOperation(request).run()
      }
      case ExtensionSessionMessageType.ListPersonalRecords: {
        const request: ConstructorParameters<
          typeof PersonalRecordsListOperation
        >[0] = { message, getManager }
        return new PersonalRecordsListOperation(request).run()
      }
      case ExtensionSessionMessageType.RevealPersonalFill: {
        const request: ConstructorParameters<
          typeof PersonalFillRevealOperation
        >[0] = { message, getManager }
        return new PersonalFillRevealOperation(request).run()
      }
      case ExtensionSessionMessageType.RevealLogin: {
        const payload = message.payload
        const grant = extensionVaultGrant(payload)
        if (
          typeof payload.origin !== 'string' ||
          typeof payload.secretId !== 'string'
        ) {
          return err(
            new SessionOperationFailure(
              SessionOperationFailureKind.InvalidRequest,
            ),
          )
        }
        const activeManager = await getManager()
        const nookTypedArgs0_2: Parameters<typeof openPasskeyVault>[0] = {
          activeManager,
          grant,
        }
        const admission2 = await openPasskeyVault(nookTypedArgs0_2)
        if (admission2.isErr()) return err(admission2.error)
        const credential = await activeManager.reveal_website_login_for_fill(
          payload.secretId,
          payload.origin,
        )
        try {
          const response: WebsiteLoginRevealResponse = {
            ok: true,
            username: credential.username,
            password: credential.password,
          }
          return ok(response)
        } finally {
          credential.free()
        }
      }
      case ExtensionSessionMessageType.ListAuthenticators: {
        const payload = message.payload
        const grant = extensionVaultGrant(payload)
        if (typeof payload.query !== 'string') {
          return err(
            new SessionOperationFailure(
              SessionOperationFailureKind.InvalidRequest,
            ),
          )
        }
        const activeManager = await getManager()
        const nookTypedArgs0_3: Parameters<typeof openPasskeyVault>[0] = {
          activeManager,
          grant,
        }
        const admission3 = await openPasskeyVault(nookTypedArgs0_3)
        if (admission3.isErr()) return err(admission3.error)
        const accounts = await activeManager.list_authenticator_accounts_js(
          payload.query,
        )
        try {
          const response: AuthenticatorAccountListResponse = {
            ok: true,
            accounts: accounts.map((account) => ({
              secretId: account.secretId,
              issuer: account.issuer,
              account: account.account,
            })),
          }
          return ok(response)
        } finally {
          accounts.forEach((account) => account.free())
        }
      }
      case ExtensionSessionMessageType.AuthenticatorCode: {
        const payload = message.payload
        const grant = extensionVaultGrant(payload)
        if (typeof payload.secretId !== 'string') {
          return err(
            new SessionOperationFailure(
              SessionOperationFailureKind.InvalidRequest,
            ),
          )
        }
        const activeManager = await getManager()
        const nookTypedArgs0_4: Parameters<typeof openPasskeyVault>[0] = {
          activeManager,
          grant,
        }
        const admission4 = await openPasskeyVault(nookTypedArgs0_4)
        if (admission4.isErr()) return err(admission4.error)
        const code = await activeManager.current_authenticator_code_for_fill(
          payload.secretId,
        )
        try {
          const response: AuthenticatorCodeResponse = {
            ok: true,
            code: code.code,
            expiresAt: code.expiresAtUnixSeconds * 1_000,
          }
          return ok(response)
        } finally {
          code.free()
        }
      }
      case ExtensionSessionMessageType.AuthenticatorEnrollPreview:
      case ExtensionSessionMessageType.AuthenticatorEnrollCode:
      case ExtensionSessionMessageType.AuthenticatorEnrollConfirm:
      case ExtensionSessionMessageType.AuthenticatorBackupAttach: {
        const authenticatorArgs: Parameters<
          typeof handleAuthenticatorEnrollmentMessage
        >[0] = {
          message,
          dependencies: {
            ensureWasm,
            getManager,
            extensionVaultGrant,
          },
        }
        return handleAuthenticatorEnrollmentMessage(authenticatorArgs)
      }
      case ExtensionSessionMessageType.PlanLoginSave:
      case ExtensionSessionMessageType.PendingLoginSave:
      case ExtensionSessionMessageType.CommitLoginSave:
      case ExtensionSessionMessageType.DismissLoginSave: {
        return new LoginSaveSessionOperations(getManager).handle(message)
      }
      case ExtensionSessionMessageType.CancelPasskey:
      case ExtensionSessionMessageType.RegisterPasskey:
      case ExtensionSessionMessageType.AssertPasskey: {
        const operationArgs: WebsitePasskeyOperationArgs = {
          message,
          getManager,
          openVault: openPasskeyVault,
          flushEvent: flushPasskeyEventToProviders,
        }
        return sessionWebsitePasskeys.handleWebsitePasskeyOperation(
          operationArgs,
        )
      }
      case ExtensionSessionMessageType.Lock: {
        pendingDevicePassphrase.cancel()
        const response: SessionAcknowledgement = { ok: true }
        return ok(response)
      }
      default:
        return err(
          new SessionOperationFailure(
            SessionOperationFailureKind.InvalidRequest,
          ),
        )
    }
  } catch (cause) {
    switch (DeviceProtectionSessionFailure.admits(message.type)) {
      case true:
        return err(DeviceProtectionSessionFailure.capture(message.type)(cause))
      case false:
        return err(
          new SessionOperationFailure(SessionOperationFailureKind.Failed),
        )
    }
  }
}
