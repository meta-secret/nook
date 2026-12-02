export const extensionSessionDocument = 'offscreen/session.html'

export enum ExtensionSessionTransportFailureKind {
  ObservationFailed = 'extension-session-document-observation-failed',
  CreationFailed = 'extension-session-document-creation-failed',
  Closed = 'extension-session-document-closed',
  DeliveryFailed = 'extension-session-delivery-failed',
  ResponseMissing = 'extension-session-response-missing',
  ClosureFailed = 'extension-session-document-closure-failed',
}

export class ExtensionSessionRuntimeClosed extends Error {
  constructor() {
    super('The extension session closed during startup.')
  }
}

/** A missing host can be reopened for a fresh, read-only status query. */
export async function classifyStatusTransportFailure(
  failure: Error,
): Promise<Error> {
  try {
    const query: Parameters<typeof chrome.runtime.getContexts>[0] = {
      contextTypes: [chrome.runtime.ContextType.OFFSCREEN_DOCUMENT],
      documentUrls: [chrome.runtime.getURL(extensionSessionDocument)],
    }
    const hosts = await chrome.runtime.getContexts(query)
    if (hosts.length === 0) return new ExtensionSessionRuntimeClosed()
  } catch {
    // Observation failed, so retain the original transport failure.
  }
  return failure
}
