import type {
  LoginSubmissionCapture,
  LoginSaveCommitEvidence,
} from '../../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import { ExtensionRuntimeRequestType } from '../../lib/extension-runtime-request-type'
import { ExtensionSessionReplyFailure } from './session-document'
import { LoginSaveBrowserSender } from './login-save-browser-sender'
import {
  NookWebsiteLoginSaveDecision,
  type WebsiteLoginSaveActionResponse,
  type WebsiteLoginSaveOfferResponse,
  type WebsiteLoginSavePendingResponse,
} from '../../lib/login-save-messages'
import { type WebsiteLoginFillResponse } from '../../lib/login-fill-messages'
import { SessionOperationFailureKind } from '../../lib/session-operation-queue'
import { ExtensionSessionMessageType } from '../../lib/extension-session-message-type'
import { backgroundVaultRuntime } from '../vault-runtime'
import { extensionSessionGrantIdentity } from '../pairing-grants'
import {
  MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE,
  type ExtensionSessionRequest,
} from '../../offscreen/session-request-adapter'
import {
  accountPickerAuthorizationIsCurrent,
  accountPickerSessions,
} from './account-pickers'
import { extensionPairingIdentity } from './pairing-identity'
import { extensionSessionLifecycle } from './session-lifecycle'
import {
  decodeLoginOperationResponse,
  decodeLoginSaveActionResponse,
  decodeWebsiteLoginFillResponse,
} from './login-session-response-adapter'
import { websiteLoginRevealSessionRequest } from './session-request-projections'
import {
  decode_website_login_save_pending_response,
  decode_website_login_save_offer_response,
} from '../../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'

type WebsiteLoginSaveSessionRequest = Extract<
  ExtensionSessionRequest,
  { type: typeof ExtensionSessionMessageType.PlanLoginSave }
>

type WebsiteLoginSaveOfferArgs = {
  message: {
    payload: {
      origin: string
      username: string
      password: string
      capture: LoginSubmissionCapture
      capturedValues: string[]
    }
  }
  sender: chrome.runtime.MessageSender
}

// The submitting document may already have navigated. Address its frame,
// never its old document, and send no offer, origin or credential metadata.
async function notifyLoginSaveStaged(
  sender: ReturnType<LoginSaveBrowserSender['read']>,
): Promise<void> {
  const notice: Parameters<typeof chrome.tabs.sendMessage>[1] = {
    type: ExtensionRuntimeRequestType.LoginSaveStaged,
  }
  const target: chrome.tabs.MessageSendOptions = { frameId: sender.frame_id }
  try {
    await chrome.tabs.sendMessage(sender.tab_id, notice, target)
  } catch {
    // A frame between documents has no receiver. Its first scan reads the
    // store after installing the listener, so there is no delivery timer.
    return
  }
}

export async function websiteLoginSaveOffer({
  message,
  sender,
}: WebsiteLoginSaveOfferArgs): Promise<WebsiteLoginSaveOfferResponse> {
  const pendingPassword = { value: message.payload.password }
  const capturedValues = [...message.payload.capturedValues]
  message.payload.capturedValues.fill('')
  const pendingUsername = { value: message.payload.username }
  message.payload.username = ''
  message.payload.password = ''
  try {
    const nookTypedArgs0_5: Parameters<
      typeof extensionPairingIdentity.isAuthorizedWebsiteSender
    >[0] = {
      sender,
      origin: message.payload.origin,
    }
    if (!extensionPairingIdentity.isAuthorizedWebsiteSender(nookTypedArgs0_5)) {
      pendingPassword.value = ''
      return {
        kind: 'rejected',
        reason: 'login-save-forbidden-origin',
      }
    }
    const captureSender: Parameters<
      typeof extensionPairingIdentity.isAuthorizedWebsiteSender
    >[0] = {
      sender,
      origin: new URL(message.payload.capture.submitted_url).origin,
    }
    switch (extensionPairingIdentity.isAuthorizedWebsiteSender(captureSender)) {
      case true:
        break
      case false:
        return { kind: 'rejected', reason: 'login-save-forbidden-origin' }
    }
    const browserSender = new LoginSaveBrowserSender(sender).read()

    const grants = await extensionPairingIdentity.passwordPairingGrants()
    const [grant] = grants
    if (!grant) {
      pendingPassword.value = ''
      return { kind: 'unavailable' }
    }

    // Dispatch the sensitive operation first. Offscreen ingress copies and
    // clears its credentials synchronously, so a document navigation cannot
    // strand the request behind a disposable sender-bound status round-trip.
    // Prefer the selected/ready vault, then the first password-filling grant.
    const nookTypedArgs0_7: WebsiteLoginSaveSessionRequest = {
      type: ExtensionSessionMessageType.PlanLoginSave,
      payload: {
        ...extensionSessionGrantIdentity(grant),
        origin: message.payload.origin,
        username: pendingUsername.value,
        password: pendingPassword.value,
        sender: browserSender,
        capture: message.payload.capture,
        capturedValues,
        queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE,
      },
    }
    const delivery0_7 = await extensionPairingIdentity

      .sendSessionMessage(nookTypedArgs0_7)
      .finally(() => {
        pendingPassword.value = ''
        nookTypedArgs0_7.payload.password = ''
        nookTypedArgs0_7.payload.username = ''
        capturedValues.fill('')
      })
    if (delivery0_7.isErr()) {
      pendingPassword.value = ''
      // The offscreen operation may have staged the offer after the next
      // document's first lookup. Only signal it to check its own scope again.
      if (delivery0_7.error instanceof ExtensionSessionReplyFailure) {
        void notifyLoginSaveStaged(browserSender)
      }
      return { kind: 'rejected', reason: delivery0_7.error.kind }
    }
    const response = delivery0_7.value
    pendingPassword.value = ''
    if (
      response &&
      typeof response === 'object' &&
      'ok' in response &&
      response.ok === false &&
      'error' in response &&
      response.error === SessionOperationFailureKind.Locked
    ) {
      return { kind: 'locked' }
    }
    if (
      !response ||
      typeof response !== 'object' ||
      !('ok' in response) ||
      response.ok !== true ||
      !('decision' in response) ||
      typeof response.decision !== 'number'
    ) {
      return {
        kind: 'rejected',
        reason: 'login-save-plan-failed',
      }
    }
    if (response.decision === NookWebsiteLoginSaveDecision.AlreadySaved) {
      return { kind: 'not-required' }
    }
    if (
      (response.decision !== NookWebsiteLoginSaveDecision.Create &&
        response.decision !== NookWebsiteLoginSaveDecision.Update) ||
      !('offerId' in response) ||
      typeof response.offerId !== 'string' ||
      !('baseline' in response) ||
      !('selection' in response)
    ) {
      return {
        kind: 'rejected',
        reason: 'login-save-plan-failed',
      }
    }
    const offer = {
      offerId: response.offerId,
      decision: response.decision,
      vaultStoreId: grant.vaultStoreId,
      vaultName: grant.vaultName,
      baseline: response.baseline,
      selection: response.selection,
    }
    const envelope: Parameters<
      typeof decode_website_login_save_offer_response
    >[0] = {
      kind: 'offer-available',
      offer,
    }
    const decoded = decode_website_login_save_offer_response(envelope)
    if (decoded.kind === 'offer-available')
      void notifyLoginSaveStaged(browserSender)
    return decoded
  } finally {
    pendingPassword.value = ''
    capturedValues.fill('')
    pendingUsername.value = ''
  }
}

type WebsiteLoginSavePendingArgs = {
  message: { payload: { origin: string } }
  sender: chrome.runtime.MessageSender
}

export async function websiteLoginSavePending({
  message,
  sender,
}: WebsiteLoginSavePendingArgs): Promise<WebsiteLoginSavePendingResponse> {
  const nookTypedArgs0_8: Parameters<
    typeof extensionPairingIdentity.isAuthorizedWebsiteSender
  >[0] = {
    sender,
    origin: message.payload.origin,
  }
  if (!extensionPairingIdentity.isAuthorizedWebsiteSender(nookTypedArgs0_8)) {
    return { ok: false, reason: 'login-save-forbidden-origin' }
  }
  const browserSender = new LoginSaveBrowserSender(sender).read()
  const grants = await extensionPairingIdentity.passwordPairingGrants()
  if (grants.length === 0) {
    // Only an authorized submission can be staged across navigation.
    // An empty grant set ends this lookup without starting a polling window.
    return { ok: false, reason: 'login-vault-not-granted' }
  }

  const nookTypedArgs0_9: Parameters<
    typeof extensionPairingIdentity.sendSessionMessage
  >[0] = {
    type: 'nook:extension-session-pending-login-save',
    payload: {
      origin: message.payload.origin,
      sender: browserSender,
      queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE,
    },
  }
  const delivery0_9 =
    await extensionPairingIdentity.sendSessionMessage(nookTypedArgs0_9)
  if (delivery0_9.isErr()) {
    return delivery0_9.error.response
  }
  const pending = delivery0_9.value
  if (
    !pending ||
    typeof pending !== 'object' ||
    !('state' in pending) ||
    pending.state !== 'available' ||
    !('offer' in pending) ||
    !pending.offer ||
    typeof pending.offer !== 'object' ||
    !('vaultStoreId' in pending.offer) ||
    typeof pending.offer.vaultStoreId !== 'string'
  ) {
    return decode_website_login_save_pending_response(pending)
  }
  const staged = pending.offer
  const grant = grants.find(
    (candidate) => candidate.vaultStoreId === staged.vaultStoreId,
  )
  if (
    !grant ||
    !('offerId' in staged) ||
    typeof staged.offerId !== 'string' ||
    !('decision' in staged) ||
    (staged.decision !== NookWebsiteLoginSaveDecision.Create &&
      staged.decision !== NookWebsiteLoginSaveDecision.Update)
  ) {
    return { ok: true, state: 'unavailable' }
  }
  const response: WebsiteLoginSavePendingResponse = {
    ok: true,
    state: 'available',
    offer: {
      offerId: staged.offerId,
      decision: staged.decision,
      vaultStoreId: grant.vaultStoreId,
      vaultName: grant.vaultName,
      baseline: staged.baseline,
      selection: staged.selection,
    },
  }
  return decode_website_login_save_pending_response(response)
}

type WebsiteLoginSaveCommitArgs = {
  message: {
    payload: {
      origin: string
      offerId: string
      evidence: LoginSaveCommitEvidence
    }
  }
  sender: chrome.runtime.MessageSender
}

export async function websiteLoginSaveCommit({
  message,
  sender,
}: WebsiteLoginSaveCommitArgs): Promise<WebsiteLoginSaveActionResponse> {
  const nookTypedArgs0_10: Parameters<
    typeof extensionPairingIdentity.isAuthorizedWebsiteSender
  >[0] = {
    sender,
    origin: message.payload.origin,
  }
  if (!extensionPairingIdentity.isAuthorizedWebsiteSender(nookTypedArgs0_10)) {
    return {
      kind: 'rejected',
      reason: 'login-save-forbidden-origin',
    }
  }
  const browserSender = new LoginSaveBrowserSender(sender).read()
  switch (message.payload.evidence.kind) {
    case 'SubmittedLogin':
      break
    case 'ExplicitAuthentication': {
      const verdict =
        await backgroundVaultRuntime.classifyAuthenticationOutcomeWithDefaultTimeout(
          message.payload.evidence.observation,
        )
      switch (verdict.allowsCredentialCommit) {
        case true:
          break
        case false:
          return {
            kind: 'rejected',
            reason: 'login-save-evidence-insufficient',
          }
      }
      break
    }
  }
  const grants = await extensionPairingIdentity.passwordPairingGrants()
  if (grants.length === 0) {
    return {
      kind: 'rejected',
      reason: 'login-save-unavailable',
    }
  }

  const nookTypedArgs0_11: Parameters<
    typeof extensionPairingIdentity.sendSessionMessage
  >[0] = {
    type: 'nook:extension-session-pending-login-save',
    payload: {
      origin: message.payload.origin,
      sender: browserSender,
      queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE,
    },
  }
  const delivery0_11 =
    await extensionPairingIdentity.sendSessionMessage(nookTypedArgs0_11)
  if (delivery0_11.isErr()) {
    return { kind: 'rejected', reason: delivery0_11.error.kind }
  }
  const pending = delivery0_11.value
  const firstGrant = grants[0]
  if (!firstGrant) {
    return { kind: 'rejected', reason: 'login-save-unavailable' }
  }
  let grant = firstGrant
  if (
    pending &&
    typeof pending === 'object' &&
    'state' in pending &&
    pending.state === 'available' &&
    'offer' in pending &&
    pending.offer &&
    typeof pending.offer === 'object' &&
    'vaultStoreId' in pending.offer &&
    typeof pending.offer.vaultStoreId === 'string'
  ) {
    const pendingVaultStoreId = pending.offer.vaultStoreId
    const matchingGrant = grants.find(
      (candidate) => candidate.vaultStoreId === pendingVaultStoreId,
    )
    if (matchingGrant) grant = matchingGrant
  }
  const nookTypedArgs0_12: Parameters<
    typeof extensionPairingIdentity.sendSessionMessage
  >[0] = {
    type: 'nook:extension-session-status',
    payload: { queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE },
  }
  const delivery0_12 =
    await extensionPairingIdentity.sendSessionMessage(nookTypedArgs0_12)
  if (delivery0_12.isErr()) {
    return { kind: 'rejected', reason: delivery0_12.error.kind }
  }
  const status = delivery0_12.value
  if (
    !status ||
    typeof status !== 'object' ||
    !extensionSessionLifecycle.isUnlockedSessionStatus(status)
  ) {
    return {
      kind: 'rejected',
      reason: 'login-save-locked',
    }
  }
  const nookTypedArgs0_13: Parameters<
    typeof extensionPairingIdentity.sendSessionMessage
  >[0] = {
    type: 'nook:extension-session-commit-login-save',
    payload: {
      ...extensionSessionGrantIdentity(grant),
      origin: message.payload.origin,
      offerId: message.payload.offerId,
      sender: browserSender,
      evidence: message.payload.evidence,
      queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE,
    },
  }
  const delivery =
    await extensionPairingIdentity.sendSessionMessage(nookTypedArgs0_13)
  if (delivery.isErr()) return { kind: 'rejected', reason: delivery.error.kind }
  const action = decodeLoginSaveActionResponse(delivery.value)
  return action.ok
    ? { kind: 'completed' }
    : {
        kind: 'rejected',
        reason: action.reason,
      }
}

type WebsiteLoginSaveDismissArgs = {
  message: { payload: { origin: string; offerId: string } }
  sender: chrome.runtime.MessageSender
}

export async function websiteLoginSaveDismiss({
  message,
  sender,
}: WebsiteLoginSaveDismissArgs): Promise<WebsiteLoginSaveActionResponse> {
  const nookTypedArgs0_14: Parameters<
    typeof extensionPairingIdentity.isAuthorizedWebsiteSender
  >[0] = {
    sender,
    origin: message.payload.origin,
  }
  if (!extensionPairingIdentity.isAuthorizedWebsiteSender(nookTypedArgs0_14)) {
    return {
      kind: 'rejected',
      reason: 'login-save-forbidden-origin',
    }
  }

  const browserSender = new LoginSaveBrowserSender(sender).read()
  const nookTypedArgs0_15: Parameters<
    typeof extensionPairingIdentity.sendSessionMessage
  >[0] = {
    type: 'nook:extension-session-dismiss-login-save',
    payload: {
      origin: message.payload.origin,
      offerId: message.payload.offerId,
      sender: browserSender,
      queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE,
    },
  }
  const delivery =
    await extensionPairingIdentity.sendSessionMessage(nookTypedArgs0_15)
  if (delivery.isErr()) return { kind: 'rejected', reason: delivery.error.kind }
  const action = decodeLoginOperationResponse(delivery.value)
  return action.ok
    ? { kind: 'completed' }
    : {
        kind: 'rejected',
        reason: action.reason,
      }
}

type WebsiteLoginFillArgs = {
  message: {
    payload: {
      origin: string
      vaultStoreId: string
      secretId: string
      authorizationGeneration: string
    }
  }
  sender: chrome.runtime.MessageSender
}

export async function websiteLoginFill({
  message,
  sender,
}: WebsiteLoginFillArgs): Promise<WebsiteLoginFillResponse> {
  const authorizationGeneration = message.payload.authorizationGeneration
  if (!accountPickerAuthorizationIsCurrent(authorizationGeneration)) {
    return { ok: false, reason: 'login-locked' }
  }
  const nookTypedArgs0_16: Parameters<
    typeof accountPickerSessions.authorizedWebsiteGrant
  >[0]['reasons'] = {
    forbidden: 'login-forbidden-origin',
    missing: 'login-vault-not-granted',
    locked: 'login-locked',
  }
  const nookTypedArgs0_2: Parameters<
    typeof accountPickerSessions.authorizedWebsiteGrant
  >[0] = {
    origin: message.payload.origin,
    vaultStoreId: message.payload.vaultStoreId,
    sender,
    reasons: nookTypedArgs0_16,
  }
  const access =
    await accountPickerSessions.authorizedWebsiteGrant(nookTypedArgs0_2)
  if ('response' in access) return access.response
  if (!accountPickerAuthorizationIsCurrent(authorizationGeneration)) {
    return { ok: false, reason: 'login-locked' }
  }
  const nookTypedArgs0_17: Parameters<
    typeof websiteLoginRevealSessionRequest
  >[0] = {
    grant: access.grant,
    origin: message.payload.origin,
    secretId: message.payload.secretId,
  }
  const delivery = await extensionPairingIdentity.sendSessionMessage(
    websiteLoginRevealSessionRequest(nookTypedArgs0_17),
  )
  if (delivery.isErr()) return delivery.error.response
  const response = decodeWebsiteLoginFillResponse(delivery.value)
  if (!accountPickerAuthorizationIsCurrent(authorizationGeneration)) {
    if (response.ok) {
      response.password = ''
      response.username = ''
    }
    return { ok: false, reason: 'login-locked' }
  }
  return response
}
