import { Schema } from 'effect'
import {
  ExtensionSessionDocumentOwner,
  ExtensionSessionDocumentStateKind,
  type ExtensionSessionTransportResult,
  type ExtensionSessionTransport,
} from './session-document'
export { extensionSessionDocument } from './session-document'
import {
  RuntimePageKind,
  simpleVaultRuntime,
} from '../../lib/simple-vault-runtime'
import { WorkerVaultPolicy } from './worker-vault-policy'
import { DeviceProtectionStatus } from '../../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import { ExtensionRuntimeRequestType } from '../../lib/extension-runtime-request-type'
import {
  VAULT_REVISION_CHANNEL,
  VaultRevisionSignal,
} from '../../lib/vault-revision-signal'
import {
  ConcreteDecoderResultKind,
  runConcreteDecoder,
} from '../../lib/concrete-decoder'
import { CompanionLauncher } from './companion-launcher'
import type {
  CompanionLauncherOpenRequest,
  CompanionLauncherSource,
} from './companion-launcher'
export { CompanionLauncherSourceKind } from './companion-launcher'
export type {
  CompanionLauncherOpenRequest,
  CompanionLauncherSource,
} from './companion-launcher'

export const SESSION_INTERACTIVE_QUEUE_TIMEOUT_MS = 4_000

type AuthenticationSurfaceNotification = {
  type: ExtensionRuntimeRequestType.RefreshAuthenticationSurfaces
}

type AuthenticationSurfaceRefreshSuccess = { ok: true }
type AuthenticationSurfaceRefreshResponse = { ok?: boolean }

type ModuleStructRequest = { ok: Schema.Literal<true> }
const moduleStructRequest: ModuleStructRequest = {
  ok: Schema.Literal(true),
}
const authenticationSurfaceRefreshSuccessSchema = Schema.Struct(
  moduleStructRequest,
) satisfies Schema.Codec<AuthenticationSurfaceRefreshSuccess>

function decodeAuthenticationSurfaceRefreshSuccess(response: unknown) {
  return Schema.decodeUnknownEffect(authenticationSurfaceRefreshSuccessSchema)(
    response,
  )
}

type AuthenticationSurfaceDeliveryRequest = {
  tabId: number
  message: AuthenticationSurfaceNotification
}

/** Owns the browser runtime resources shared by these interactions. */
export class ExtensionSessionLifecycle {
  private readonly launcher = new CompanionLauncher()
  private readonly vaultRevision = new VaultRevisionSignal(
    new BroadcastChannel(VAULT_REVISION_CHANNEL),
  )

  static directEntrySource(): CompanionLauncherSource {
    return CompanionLauncher.directEntrySource()
  }

  static sourceFromTab(tab: chrome.tabs.Tab): CompanionLauncherSource {
    return CompanionLauncher.sourceFromTab(tab)
  }

  static sourceFromSender(
    sender: chrome.runtime.MessageSender,
  ): CompanionLauncherSource {
    return CompanionLauncher.sourceFromSender(sender)
  }

  private readonly document = new ExtensionSessionDocumentOwner()

  async ensureExtensionSessionDocument(): Promise<
    ExtensionSessionTransportResult<ExtensionSessionTransport>
  > {
    return this.document.open()
  }

  openSessionDocument(): Promise<
    ExtensionSessionTransportResult<ExtensionSessionTransport>
  > {
    return this.document.open()
  }

  closeExtensionSessionDocument(): Promise<
    ExtensionSessionTransportResult<ExtensionSessionDocumentStateKind.Closed>
  > {
    return this.document.close()
  }

  isUnlockedSessionStatus(status: unknown): boolean {
    return Boolean(
      status &&
      typeof status === 'object' &&
      'status' in status &&
      status.status === DeviceProtectionStatus.Unlocked,
    )
  }

  async openSimpleVault(path = ''): Promise<void> {
    const nookTypedArgs0_1: Parameters<typeof chrome.tabs.create>[0] = {
      url: await simpleVaultRuntime.runtimeSimpleVaultUrl(path),
    }
    await chrome.tabs.create(nookTypedArgs0_1)
  }

  private async authenticationSurfaceTabId(
    tab: chrome.tabs.Tab,
  ): Promise<number | false> {
    if (
      typeof tab.id !== 'number' ||
      !Number.isInteger(tab.id) ||
      typeof tab.url !== 'string'
    ) {
      return false
    }
    try {
      const protocol = new URL(tab.url).protocol
      if (!['http:', 'https:'].includes(protocol)) return false
    } catch {
      return false
    }
    switch (await WorkerVaultPolicy.classify(tab.url)) {
      case RuntimePageKind.Vault:
        return false
      case RuntimePageKind.Website:
        return tab.id
    }
  }

  private async deliverAuthenticationSurfaceNotification({
    tabId,
    message,
  }: AuthenticationSurfaceDeliveryRequest): Promise<void> {
    const sendTabMessage = ({
      tabId: targetTabId,
      message: targetMessage,
    }: AuthenticationSurfaceDeliveryRequest): Promise<AuthenticationSurfaceRefreshResponse> =>
      chrome.tabs.sendMessage(targetTabId, targetMessage)
    const request: AuthenticationSurfaceDeliveryRequest = { tabId, message }
    const response = await sendTabMessage(request)
    const decoded = runConcreteDecoder(
      decodeAuthenticationSurfaceRefreshSuccess,
      response,
    )
    if (decoded.kind === ConcreteDecoderResultKind.Rejected) {
      throw new Error('authentication surface refresh rejected')
    }
  }

  private async notifyAuthenticationSurfaces(
    message: AuthenticationSurfaceNotification,
  ): Promise<void> {
    const queryArgs: Parameters<typeof chrome.tabs.query>[0] = {}
    const tabs = await new Promise<chrome.tabs.Tab[]>((resolve) => {
      chrome.tabs.query(queryArgs, resolve)
    })
    const eligibleTabIds: number[] = []
    for (const tab of tabs) {
      const tabId = await this.authenticationSurfaceTabId(tab)
      if (tabId !== false) eligibleTabIds.push(tabId)
    }
    const deliveries = await Promise.allSettled(
      eligibleTabIds.map((tabId) => {
        const deliveryRequest: AuthenticationSurfaceDeliveryRequest = {
          tabId,
          message,
        }
        return this.deliverAuthenticationSurfaceNotification(deliveryRequest)
      }),
    )
    if (deliveries.some((delivery) => delivery.status === 'rejected')) {
      throw new Error('authentication surface refresh delivery failed')
    }
  }

  /** Tell what shows Nook state that it changed: the side panel on the
   * vault revision channel, and site widgets through their tabs. */
  refreshAuthenticationSurfaces(): Promise<void> {
    this.vaultRevision.raise()
    const args: AuthenticationSurfaceNotification = {
      type: ExtensionRuntimeRequestType.RefreshAuthenticationSurfaces,
    }
    return this.notifyAuthenticationSurfaces(args)
  }

  openCompanionLauncher(request: CompanionLauncherOpenRequest): Promise<void> {
    return this.launcher.openCompanionLauncher(request)
  }

  openCompanionLauncherBestEffort(request: CompanionLauncherOpenRequest): void {
    this.launcher.openCompanionLauncherBestEffort(request)
  }
}

export const extensionSessionLifecycle = new ExtensionSessionLifecycle()
