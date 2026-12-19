import { ExtensionSessionDeviceProtectionStatusWire } from '../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import { ExtensionRuntimeRequestType } from './extension-runtime-request-type'
import {
  classifyStatusTransportFailure,
  ExtensionSessionRuntimeClosed,
  ExtensionSessionTransportFailureKind,
} from './extension-session-document'
export { ExtensionSessionRuntimeClosed } from './extension-session-document'
import { ExtensionSessionMessageType } from './extension-session-message-type'
import {
  default as initNookWasm,
  decode_device_passphrase_setup_response,
  decode_passkey_setup_material_response,
  decode_passkey_unlock_material_response,
  build_passkey_creation_options,
  build_passkey_prf_request_options,
  build_passkey_recovery_request_options,
  configure_vault_application,
  default_password_generation_options,
  DeviceMode,
  decode_extension_session_status_details,
  decode_extension_session_device_response,
  type ExtensionSessionDeviceWire,
  generate_password,
  type NookKeyringConnectionStart,
  resolve_preferred_app_locale,
  VaultApplication,
  type NookAppLocale,
  type NookStoredLocale,
} from '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import {
  clearExtensionSessionSensitiveRequest,
  type ExtensionSessionNonImportRequest,
  type ExtensionSessionQueue,
  MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE,
} from '../offscreen/session-request-adapter'
import {
  PasskeyCeremonyFailure,
  DeviceProtectionSessionFailure,
} from './passkey-ceremony-error'

enum ExtensionWasmStartupKind {
  NotStarted = 'not-started',
  Initializing = 'initializing',
}

type ExtensionWasmStartup =
  | { kind: ExtensionWasmStartupKind.NotStarted }
  | {
      kind: ExtensionWasmStartupKind.Initializing
      operation: ReturnType<typeof initNookWasm>
    }

export type {
  ExtensionSessionDeviceWire,
  NookAppLocale,
  NookStoredLocale,
} from '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'

export { ExtensionSessionDeviceProtectionStatusWire as DeviceProtectionStatus }
export type { NookKeyringConnectionStart }

type ExtensionControlPayload = { queue: ExtensionSessionQueue }

type ExtensionStatusRequest = {
  type: typeof ExtensionSessionMessageType.Status
  payload: ExtensionControlPayload
}

type ExtensionBeginPasskeySetupRequest = {
  type: typeof ExtensionSessionMessageType.BeginPasskeySetup
  payload: ExtensionControlPayload
}

type ExtensionFinishPasskeySetupRequest = {
  type: typeof ExtensionSessionMessageType.FinishPasskeySetup
  payload: {
    passkeyLabel: string
    credentialId: number[]
    userHandle: number[]
    prfInput: number[]
    prfOutput: number[]
    deviceMode: DeviceMode
    queue: ExtensionSessionQueue
  }
}

type ExtensionRecoverPasskeyRequest = {
  type: typeof ExtensionSessionMessageType.RecoverPasskey
  payload: {
    credentialId: number[]
    userHandle: number[]
    prfOutput: number[]
    queue: ExtensionSessionQueue
  }
}

type ExtensionUnlockOptionsRequest = {
  type: typeof ExtensionSessionMessageType.UnlockOptions
  payload: ExtensionControlPayload
}

type ExtensionUnlockPasskeyRequest = {
  type: typeof ExtensionSessionMessageType.UnlockPasskey
  payload: { prfOutput: number[]; queue: ExtensionSessionQueue }
}

export type CompanionVaultSummaryArgs = {
  vaultStoreId: string
  appId: string
  appPublicKey: string
  appSigningPublicKey: string
}

export type CompanionVaultSummary = {
  secretCount: number
}

type ExtensionVaultSummaryRequest = {
  type: typeof ExtensionSessionMessageType.VaultSummary
  payload: CompanionVaultSummaryArgs & ExtensionControlPayload
}

type ExtensionBeginKeyringConnectionRequest = {
  type: typeof ExtensionSessionMessageType.BeginKeyringConnection
  payload: { label: string; queue: ExtensionSessionQueue }
}

type ExtensionCancelKeyringConnectionRequest = {
  type: typeof ExtensionSessionMessageType.CancelKeyringConnection
  payload: ExtensionControlPayload
}

type ExtensionActivateKeyringRequest = {
  type: typeof ExtensionSessionMessageType.ActivateKeyring
  payload: { appId: string; queue: ExtensionSessionQueue }
}

type DevicePassphraseRequest<Type extends ExtensionSessionMessageType> =
  Extract<ExtensionSessionNonImportRequest, { type: Type }>

type DeviceProtectionRequest =
  | DevicePassphraseRequest<
      typeof ExtensionSessionMessageType.FinishDevicePassphraseSetup
    >
  | DevicePassphraseRequest<
      typeof ExtensionSessionMessageType.UnlockDevicePassphrase
    >
  | ExtensionFinishPasskeySetupRequest
  | ExtensionRecoverPasskeyRequest
  | ExtensionUnlockPasskeyRequest

type ExtensionSessionRequest =
  | ExtensionBeginKeyringConnectionRequest
  | ExtensionCancelKeyringConnectionRequest
  | ExtensionActivateKeyringRequest
  | ExtensionStatusRequest
  | DevicePassphraseRequest<
      typeof ExtensionSessionMessageType.BeginDevicePassphraseSetup
    >
  | DevicePassphraseRequest<
      typeof ExtensionSessionMessageType.CancelDevicePassphraseSetup
    >
  | ExtensionBeginPasskeySetupRequest
  | DeviceProtectionRequest
  | ExtensionUnlockOptionsRequest
  | ExtensionVaultSummaryRequest

type ExtensionRuntimeRequest =
  { type: ExtensionRuntimeRequestType.EnsureRuntime } | ExtensionSessionRequest

type PublicKeyCredentialWithPrf = PublicKeyCredential

export enum ExtensionSessionDeviceStateKind {
  Locked = 'locked',
  Active = 'active',
}

export type ExtensionSessionDeviceState =
  | { kind: ExtensionSessionDeviceStateKind.Locked }
  | {
      kind: ExtensionSessionDeviceStateKind.Active
      device: ExtensionSessionDeviceWire
    }

export type ExtensionAppLocalePreferences = {
  readonly saved: NookStoredLocale
  readonly languages: string[]
}

const missingRuntimeReply = Symbol('missing extension reply')

type ExtensionRuntimeResponseDecoder<Response> = (response: unknown) => Response

type ExtensionRuntimeMessageRequest<Response> = {
  readonly message: ExtensionRuntimeRequest
  readonly decode: ExtensionRuntimeResponseDecoder<Response>
}

type ExtensionSessionResponseRequest<Response> = {
  readonly message: ExtensionSessionRequest
  readonly decode: ExtensionRuntimeResponseDecoder<Response>
}

type ExtensionRuntimeStartupResponse =
  { readonly ok: true } | { readonly ok: false; readonly reason?: string }

/** Owns the browser runtime resources shared by these interactions. */
class ExtensionWasmRuntime {
  private extensionWasmStartup: ExtensionWasmStartup = {
    kind: ExtensionWasmStartupKind.NotStarted,
  }
  ensureNookWasm() {
    if (
      this.extensionWasmStartup.kind === ExtensionWasmStartupKind.Initializing
    ) {
      return this.extensionWasmStartup.operation
    }
    const operation = initNookWasm().then((value) => {
      configure_vault_application(VaultApplication.Extension)
      return value
    })
    this.extensionWasmStartup = {
      kind: ExtensionWasmStartupKind.Initializing,
      operation,
    }
    return operation
  }

  private runtimeMessage<Response>(
    request: ExtensionRuntimeMessageRequest<Response>,
  ): Promise<Response> {
    return new Promise<Response>((...[resolve, reject]) => {
      chrome.runtime.sendMessage(
        request.message,
        (runtimeResponse: unknown = missingRuntimeReply) => {
          const transportError = chrome.runtime.lastError?.message
          if (
            request.message.type === ExtensionSessionMessageType.Status &&
            (transportError || runtimeResponse === missingRuntimeReply)
          ) {
            const failure = new Error(
              transportError || 'Extension session returned no response.',
            )
            void classifyStatusTransportFailure(failure).then(reject)
            return
          }
          if (transportError) {
            reject(new Error(transportError))
            return
          }
          try {
            resolve(request.decode(runtimeResponse))
          } catch (cause) {
            switch (
              DeviceProtectionSessionFailure.admits(request.message.type)
            ) {
              case true: {
                switch (true) {
                  case !!runtimeResponse &&
                    typeof runtimeResponse === 'object' &&
                    'ok' in runtimeResponse &&
                    runtimeResponse.ok === false:
                    reject(PasskeyCeremonyFailure.session(runtimeResponse))
                    break
                  case true:
                    reject(cause)
                }
                break
              }
              case false:
                reject(
                  new Error('Extension session returned a malformed response.'),
                )
            }
          }
        },
      )
    })
  }

  private async sessionResponse<Response>(
    request: ExtensionSessionResponseRequest<Response>,
  ): Promise<Response> {
    await this.ensureNookWasm()

    const runtimeStartupRequest: ExtensionRuntimeMessageRequest<ExtensionRuntimeStartupResponse> =
      {
        message: { type: ExtensionRuntimeRequestType.EnsureRuntime },
        decode: (response): ExtensionRuntimeStartupResponse => {
          if (
            !response ||
            typeof response !== 'object' ||
            Array.isArray(response)
          ) {
            throw new Error(
              'Extension session runtime returned a malformed response.',
            )
          }
          if ('ok' in response && response.ok === true) return { ok: true }
          return {
            ok: false,
            ...('reason' in response && typeof response.reason === 'string'
              ? { reason: response.reason }
              : {}),
          }
        },
      }
    const runtime = await this.runtimeMessage(runtimeStartupRequest)
    if (!runtime.ok) {
      if (runtime.reason === ExtensionSessionTransportFailureKind.Closed) {
        throw new ExtensionSessionRuntimeClosed()
      }
      const reason = runtime.reason
      const failure = new Error(
        reason || 'Extension session runtime could not start.',
      )
      if (
        request.message.type === ExtensionSessionMessageType.Status &&
        (reason === ExtensionSessionTransportFailureKind.CreationFailed ||
          reason === ExtensionSessionTransportFailureKind.DeliveryFailed ||
          reason === ExtensionSessionTransportFailureKind.ResponseMissing)
      ) {
        throw await classifyStatusTransportFailure(failure)
      }
      throw failure
    }
    const sessionRuntimeRequest: ExtensionRuntimeMessageRequest<Response> = {
      message: request.message,
      decode: (response) => {
        if (
          !response ||
          typeof response !== 'object' ||
          Array.isArray(response) ||
          !('ok' in response) ||
          response.ok !== true
        ) {
          throw new Error(
            response &&
              typeof response === 'object' &&
              'error' in response &&
              typeof response.error === 'string'
              ? response.error
              : 'Extension session operation failed.',
          )
        }
        return request.decode(response)
      },
    }
    return this.runtimeMessage(sessionRuntimeRequest)
  }

  private byteView(value: ArrayBuffer | ArrayBufferView): Uint8Array {
    if (value instanceof ArrayBuffer) return new Uint8Array(value)
    return new Uint8Array(value.buffer, value.byteOffset, value.byteLength)
  }

  private credentialId(credential: PublicKeyCredential): number[] {
    return Array.from(this.byteView(credential.rawId))
  }

  private assertionUserHandle(credential: PublicKeyCredential): number[] {
    const response = credential.response
    if (!(response instanceof AuthenticatorAssertionResponse)) {
      throw new Error(
        'Passkey assertion did not include an assertion response.',
      )
    }
    if (!response.userHandle) {
      throw new Error('Passkey assertion did not include its user handle.')
    }
    return Array.from(this.byteView(response.userHandle))
  }

  private prfOutput(credential: PublicKeyCredential): number[] {
    const prf = credential.getClientExtensionResults().prf
    // `enabled` reports registration support; assertion results are authoritative
    // when the browser returns the requested PRF output.
    if (!prf?.results?.first) {
      throw PasskeyCeremonyFailure.missingPrf()
    }
    const output = this.byteView(prf.results.first)
    try {
      return Array.from(output)
    } finally {
      output.fill(0)
    }
  }

  private credentials(): CredentialsContainer {
    // Insecure origins commonly conceal the API. Check the context first
    // to distinguish a browser refusal from an unavailable API.
    switch (window.isSecureContext === true) {
      case false:
        throw PasskeyCeremonyFailure.blocked()
      case true:
        break
    }
    switch (
      Boolean(window.PublicKeyCredential) &&
      Boolean(navigator.credentials)
    ) {
      case false:
        throw PasskeyCeremonyFailure.unavailable()
      case true:
        return navigator.credentials
    }
  }

  private async getPasskey(
    options: CredentialRequestOptions,
  ): Promise<PublicKeyCredentialWithPrf> {
    const credentials = this.credentials()
    try {
      const credential = await credentials.get(options)
      if (!(credential instanceof PublicKeyCredential)) {
        throw PasskeyCeremonyFailure.aborted()
      }
      return credential
    } catch (error) {
      throw PasskeyCeremonyFailure.browser(error)
    }
  }

  private async createPasskey(
    options: CredentialCreationOptions,
  ): Promise<PublicKeyCredentialWithPrf> {
    const credentials = this.credentials()
    try {
      const credential = await credentials.create(options)
      if (!(credential instanceof PublicKeyCredential)) {
        throw PasskeyCeremonyFailure.aborted()
      }
      return credential
    } catch (error) {
      throw PasskeyCeremonyFailure.browser(error)
    }
  }

  async extensionDeviceProtectionStatus(): Promise<ExtensionSessionDeviceProtectionStatusWire> {
    const request: ExtensionStatusRequest = {
      type: ExtensionSessionMessageType.Status,
      payload: { queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE },
    }
    const statusResponseRequest: ExtensionSessionResponseRequest<
      ReturnType<typeof decode_extension_session_status_details>
    > = {
      message: request,
      decode: (response) => decode_extension_session_status_details(response),
    }
    const status = await this.sessionResponse(statusResponseRequest)
    const deviceStatus = status.status
    if (typeof deviceStatus !== 'number') {
      throw new Error('Extension device protection status is unavailable.')
    }

    if (
      deviceStatus === ExtensionSessionDeviceProtectionStatusWire.Missing ||
      deviceStatus ===
        ExtensionSessionDeviceProtectionStatusWire.DevicePassphrase ||
      deviceStatus === ExtensionSessionDeviceProtectionStatusWire.Passkey ||
      deviceStatus === ExtensionSessionDeviceProtectionStatusWire.Unlocked
    ) {
      return deviceStatus
    }
    if (
      deviceStatus === ExtensionSessionDeviceProtectionStatusWire.Loading ||
      deviceStatus === ExtensionSessionDeviceProtectionStatusWire.Error ||
      deviceStatus === ExtensionSessionDeviceProtectionStatusWire.Unknown
    ) {
      throw new Error(
        `Unsupported extension device protection status: ${deviceStatus}`,
      )
    }
    throw new Error('Unsupported extension device protection status.')
  }

  async extensionSessionDevice(): Promise<ExtensionSessionDeviceState> {
    const request: ExtensionStatusRequest = {
      type: ExtensionSessionMessageType.Status,
      payload: { queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE },
    }
    const statusResponseRequest: ExtensionSessionResponseRequest<
      ReturnType<typeof decode_extension_session_status_details>
    > = {
      message: request,
      decode: (response) => decode_extension_session_status_details(response),
    }
    const status = await this.sessionResponse(statusResponseRequest)
    if (status.kind === 'inactive') {
      return { kind: ExtensionSessionDeviceStateKind.Locked }
    }
    return {
      kind: ExtensionSessionDeviceStateKind.Active,
      device: status.device,
    }
  }

  async extensionVaultSummary(
    args: CompanionVaultSummaryArgs,
  ): Promise<CompanionVaultSummary> {
    const request: ExtensionVaultSummaryRequest = {
      type: ExtensionSessionMessageType.VaultSummary,
      payload: { ...args, queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE },
    }
    const summaryResponseRequest: ExtensionSessionResponseRequest<CompanionVaultSummary> =
      {
        message: request,
        decode: (response) => {
          if (
            !response ||
            typeof response !== 'object' ||
            !('secretCount' in response) ||
            typeof response.secretCount !== 'number' ||
            !Number.isSafeInteger(response.secretCount) ||
            response.secretCount < 0
          ) {
            throw new Error('Extension vault summary is unavailable.')
          }
          return { secretCount: response.secretCount }
        },
      }
    return this.sessionResponse(summaryResponseRequest)
  }

  /** The page owns its copy until the session replies or fails, including
   * startup errors. The offscreen receiver clears its separate message copy. */
  private async protectedDevice(
    message: DeviceProtectionRequest,
  ): Promise<ExtensionSessionDeviceWire> {
    const request: ExtensionSessionResponseRequest<
      ReturnType<typeof decode_extension_session_device_response>
    > = {
      message,
      decode: (response) => decode_extension_session_device_response(response),
    }
    try {
      const response = await this.sessionResponse(request)
      return response.device
    } finally {
      clearExtensionSessionSensitiveRequest(message)
    }
  }

  async beginDevicePassphraseSetup(): Promise<string> {
    const request: ExtensionSessionResponseRequest<string> = {
      message: {
        type: ExtensionSessionMessageType.BeginDevicePassphraseSetup,
        payload: { queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE },
      },
      decode: (response) => decode_device_passphrase_setup_response(response),
    }
    return this.sessionResponse(request)
  }

  async cancelDevicePassphraseSetup(): Promise<void> {
    const request: ExtensionSessionResponseRequest<void> = {
      message: {
        type: ExtensionSessionMessageType.CancelDevicePassphraseSetup,
        payload: { queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE },
      },
      decode: (response) => this.acknowledged(response),
    }
    return this.sessionResponse(request)
  }

  async finishDevicePassphraseSetup(
    pin: string,
  ): Promise<ExtensionSessionDeviceWire> {
    const message: DeviceProtectionRequest = {
      type: ExtensionSessionMessageType.FinishDevicePassphraseSetup,
      payload: { pin, queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE },
    }
    return this.protectedDevice(message)
  }

  async unlockDevicePassphrase(
    pin: string,
  ): Promise<ExtensionSessionDeviceWire> {
    const message: DeviceProtectionRequest = {
      type: ExtensionSessionMessageType.UnlockDevicePassphrase,
      payload: { pin, queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE },
    }
    return this.protectedDevice(message)
  }

  async createExtensionPasskey(
    passkeyLabel: string,
  ): Promise<ExtensionSessionDeviceWire> {
    await this.ensureNookWasm()
    const beginRequest: ExtensionBeginPasskeySetupRequest = {
      type: ExtensionSessionMessageType.BeginPasskeySetup,
      payload: { queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE },
    }
    const setupResponseRequest: ExtensionSessionResponseRequest<
      ReturnType<typeof decode_passkey_setup_material_response>
    > = {
      message: beginRequest,
      decode: (response) => decode_passkey_setup_material_response(response),
    }
    const setup = await this.sessionResponse(setupResponseRequest)
    const creationOptions = build_passkey_creation_options(
      '',
      'Nook Extension',
      passkeyLabel,
      new Uint8Array(setup.userHandle),
      new Uint8Array(setup.prfInput),
    )
    const created = await this.createPasskey(creationOptions)
    const prfRequest = build_passkey_prf_request_options(
      '',
      new Uint8Array(this.credentialId(created)),
      new Uint8Array(setup.prfInput),
    )
    const asserted = await this.getPasskey(prfRequest)
    const finishRequest: ExtensionFinishPasskeySetupRequest = {
      type: ExtensionSessionMessageType.FinishPasskeySetup,
      payload: {
        passkeyLabel,
        credentialId: this.credentialId(created),
        userHandle: setup.userHandle,
        prfInput: setup.prfInput,
        prfOutput: this.prfOutput(asserted),
        deviceMode: DeviceMode.AntiHacker,
        queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE,
      },
    }
    return this.protectedDevice(finishRequest)
  }

  async recoverExtensionPasskey(): Promise<ExtensionSessionDeviceWire> {
    await this.ensureNookWasm()
    const options = build_passkey_recovery_request_options('')
    const credential = await this.getPasskey(options)
    const request: ExtensionRecoverPasskeyRequest = {
      type: ExtensionSessionMessageType.RecoverPasskey,
      payload: {
        credentialId: this.credentialId(credential),
        userHandle: this.assertionUserHandle(credential),
        prfOutput: this.prfOutput(credential),
        queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE,
      },
    }
    return this.protectedDevice(request)
  }

  async unlockExtensionPasskey(): Promise<ExtensionSessionDeviceWire> {
    await this.ensureNookWasm()
    const optionsRequest: ExtensionUnlockOptionsRequest = {
      type: ExtensionSessionMessageType.UnlockOptions,
      payload: { queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE },
    }
    const materialResponseRequest: ExtensionSessionResponseRequest<
      ReturnType<typeof decode_passkey_unlock_material_response>
    > = {
      message: optionsRequest,
      decode: (response) => decode_passkey_unlock_material_response(response),
    }
    const material = await this.sessionResponse(materialResponseRequest)
    const options = build_passkey_prf_request_options(
      '',
      new Uint8Array(material.credentialId),
      new Uint8Array(material.prfInput),
    )
    const credential = await this.getPasskey(options)
    const request: ExtensionUnlockPasskeyRequest = {
      type: ExtensionSessionMessageType.UnlockPasskey,
      payload: {
        prfOutput: this.prfOutput(credential),
        queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE,
      },
    }
    return this.protectedDevice(request)
  }

  /** Start connecting one more keyring: the unlocked key joins it, or a
   * new keyring named `label` waits for its own passkey. */
  async beginKeyringConnection(
    label: string,
  ): Promise<NookKeyringConnectionStart> {
    const request: ExtensionBeginKeyringConnectionRequest = {
      type: ExtensionSessionMessageType.BeginKeyringConnection,
      payload: { label, queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE },
    }
    const responseRequest: ExtensionSessionResponseRequest<NookKeyringConnectionStart> =
      {
        message: request,
        decode: (response) => {
          if (
            response &&
            typeof response === 'object' &&
            'ok' in response &&
            response.ok === true &&
            'start' in response &&
            (response.start === 'current-key' ||
              response.start === 'new-key-staged')
          )
            return response.start
          throw new Error('Extension keyring connection did not start.')
        },
      }
    return this.sessionResponse(responseRequest)
  }

  /** Drop the keyring staged for a key the person did not set up. */
  async cancelKeyringConnection(): Promise<void> {
    const request: ExtensionCancelKeyringConnectionRequest = {
      type: ExtensionSessionMessageType.CancelKeyringConnection,
      payload: { queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE },
    }
    const responseRequest: ExtensionSessionResponseRequest<void> = {
      message: request,
      decode: (response) => this.acknowledged(response),
    }
    await this.sessionResponse(responseRequest)
  }

  /** Use another keyring of this extension; it opens with its own unlock. */
  async activateKeyring(appId: string): Promise<void> {
    const request: ExtensionActivateKeyringRequest = {
      type: ExtensionSessionMessageType.ActivateKeyring,
      payload: { appId, queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE },
    }
    const responseRequest: ExtensionSessionResponseRequest<void> = {
      message: request,
      decode: (response) => this.acknowledged(response),
    }
    await this.sessionResponse(responseRequest)
  }

  private acknowledged(response: unknown): void {
    if (
      response &&
      typeof response === 'object' &&
      'ok' in response &&
      response.ok === true
    )
      return
    throw new Error('Extension session refused the keyring request.')
  }

  async generateSuggestedPassword(): Promise<string> {
    await this.ensureNookWasm()
    return generate_password(default_password_generation_options())
  }

  async selectExtensionAppLocale(
    request: ExtensionAppLocalePreferences,
  ): Promise<NookAppLocale> {
    await this.ensureNookWasm()
    return resolve_preferred_app_locale(request.saved, request.languages)
  }
}

export const extensionWasmRuntime = new ExtensionWasmRuntime()
