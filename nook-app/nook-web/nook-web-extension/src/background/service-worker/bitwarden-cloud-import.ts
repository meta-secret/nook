import {
  BITWARDEN_POPUP_IMPORT,
  PROTON_PASS_POPUP_IMPORT,
  readBitwardenSealedInput,
  readBitwardenImportResponse,
  rejectedBitwardenImport,
  type BitwardenCloudImportResponse,
} from '../../lib/bitwarden-import-wire'
import type { BrowserRuntimeMessage } from '../../lib/browser-runtime-message'
import { ExtensionSessionMessageType } from '../../lib/extension-session-message-type'
import {
  MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE,
  type ExtensionSessionTransportRequest,
} from '../../offscreen/session-request-adapter'
import {
  isBitwardenImportPopup,
  isProtonPassImportPopup,
} from './bitwarden-import-sender'
import { extensionPairingIdentity } from './pairing-identity'

type PopupImportRequest = {
  sender: chrome.runtime.MessageSender
  message: BrowserRuntimeMessage
}

export async function routeCloudImport(
  request: PopupImportRequest,
): Promise<BitwardenCloudImportResponse> {
  const origin: Parameters<typeof isBitwardenImportPopup>[0] = {
    sender: request.sender,
    runtimeId: chrome.runtime.id,
    popupUrl: chrome.runtime.getURL('popup/index.html'),
  }
  const bitwarden =
    request.message.type === BITWARDEN_POPUP_IMPORT &&
    isBitwardenImportPopup(origin)
  const proton =
    request.message.type === PROTON_PASS_POPUP_IMPORT &&
    isProtonPassImportPopup(origin)
  if (!bitwarden && !proton) return rejectedBitwardenImport
  if (typeof request.message.payload !== 'object')
    return rejectedBitwardenImport
  const payload = readBitwardenSealedInput(request.message.payload)
  const sealedPayload = {
    ...payload,
    queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE,
  }
  const sessionMessage: ExtensionSessionTransportRequest = {
    type: proton
      ? ExtensionSessionMessageType.ProtonPassImport
      : ExtensionSessionMessageType.BitwardenImport,
    payload: sealedPayload,
  }
  try {
    const result =
      await extensionPairingIdentity.sendSessionMessage(sessionMessage)
    return result.match(
      readBitwardenImportResponse,
      () => rejectedBitwardenImport,
    )
  } finally {
    sealedPayload.sealedInput = ''
  }
}
