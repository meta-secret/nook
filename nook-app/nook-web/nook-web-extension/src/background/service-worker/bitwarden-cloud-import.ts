import {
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
import { isBitwardenImportPopup } from './bitwarden-import-sender'
import { extensionPairingIdentity } from './pairing-identity'

type PopupImportRequest = {
  sender: chrome.runtime.MessageSender
  message: BrowserRuntimeMessage
}

export async function routeBitwardenImport(
  request: PopupImportRequest,
): Promise<BitwardenCloudImportResponse> {
  const origin: Parameters<typeof isBitwardenImportPopup>[0] = {
    sender: request.sender,
    runtimeId: chrome.runtime.id,
    popupUrl: chrome.runtime.getURL('popup/index.html'),
  }
  if (!isBitwardenImportPopup(origin)) return rejectedBitwardenImport
  if (typeof request.message.payload !== 'object')
    return rejectedBitwardenImport
  const payload = readBitwardenSealedInput(request.message.payload)
  const sessionMessage: ExtensionSessionTransportRequest = {
    type: ExtensionSessionMessageType.BitwardenImport,
    payload: { ...payload, queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE },
  }
  try {
    const result =
      await extensionPairingIdentity.sendSessionMessage(sessionMessage)
    return result.match(
      readBitwardenImportResponse,
      () => rejectedBitwardenImport,
    )
  } finally {
    sessionMessage.payload.sealedInput = ''
  }
}
