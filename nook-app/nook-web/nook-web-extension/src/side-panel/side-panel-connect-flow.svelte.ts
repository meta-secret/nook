import { Effect } from 'effect'
import {
  extensionWasmRuntime,
  type ExtensionSessionDeviceWire,
} from '../lib/nook-wasm'
import {
  KeyringKeyCancelOutcome,
  type DeviceProtectionUnlock,
} from '../popup/device-protection-ceremony'
import { ExternalSenderTrustPolicy } from '../background/service-worker/routing-trust'
import {
  SidePanelConnectActivity,
  SidePanelConnectFailure,
  SidePanelConnectFollowUp,
  SidePanelConnectKind,
  SidePanelConnectStep,
  SidePanelConnects,
  SidePanelTabActivationKind,
  type SidePanelConnect,
  type SidePanelTabActivation,
} from './side-panel-connect-state'
import {
  SidePanelConnectSessions,
  type SidePanelConnectEvent,
} from './side-panel-connect-port'
import {
  SidePanelWindowKind,
  type SidePanelPairing,
  type SidePanelRuntime,
  type SidePanelWindow,
} from './side-panel-runtime'

/** Which key the unlocked view can connect the next keyring with. */
export enum SidePanelConnectingDeviceKind {
  /** The panel is not unlocked: nothing connects. */
  NotUnlocked = 'not-unlocked',
  /** Unlocked, but the session holds no active key. */
  Locked = 'locked',
  Active = 'active',
}

export type SidePanelConnectingDevice =
  | { readonly kind: SidePanelConnectingDeviceKind.NotUnlocked }
  | { readonly kind: SidePanelConnectingDeviceKind.Locked }
  | {
      readonly kind: SidePanelConnectingDeviceKind.Active
      readonly device: ExtensionSessionDeviceWire
    }

/** What the connect flow needs from the panel around it. */
export interface SidePanelConnectFlowHost {
  connectingDevice(): SidePanelConnectingDevice
  panelWindow(): SidePanelWindow
  /** The name the connect page shows for this browser's key. */
  deviceLabel(): string
  /** Show a fresh passkey ceremony for the next keyring's key. */
  restartCeremony(): void
  /** The next keyring's key unlocked: show the panel unlocked with it. */
  keyringUnlocked(device: ExtensionSessionDeviceWire): void
  /** The keyring was approved: read the paired vaults again. */
  readVaults(): void
  clearAlert(): void
  /** Bringing the Nook tab to the front failed. */
  focusFailed(): void
}

export type SidePanelConnectFlowRequest = {
  readonly host: SidePanelConnectFlowHost
  readonly runtime: SidePanelRuntime
}

/**
 * Connecting a keyring from the panel: Rust picks the connecting key (or
 * stages a new one, set up in place), the service worker opens or reuses
 * the one Nook tab, and the panel follows the steps that tab reports.
 */
export class SidePanelConnectFlow {
  connect = $state<SidePanelConnect>({ kind: SidePanelConnectKind.Idle })

  /** A tab switch while the Nook tab opens, applied once its id arrives. */
  private opening: SidePanelTabActivation = {
    kind: SidePanelTabActivationKind.None,
  }

  /** The person unlocked or set up the extension in this panel. */
  private unlockedHere = false

  /** Whether this panel already started the first connect on its own. */
  private firstConnectStarted = false

  /** The connect page's port, admitted by the Simple Vault origin rule. */
  private readonly sessions = new SidePanelConnectSessions(
    ExternalSenderTrustPolicy,
  )

  constructor(private readonly request: SidePanelConnectFlowRequest) {}

  /** Drop a running connect: the card returns. */
  stop(): void {
    this.sessions.end()
    this.connect = { kind: SidePanelConnectKind.Idle }
  }

  /** The card's close button: a starting connect keeps it. */
  close(): void {
    switch (this.connect.kind) {
      case SidePanelConnectKind.Starting:
      case SidePanelConnectKind.KeyringKey:
        return
      case SidePanelConnectKind.Idle:
      case SidePanelConnectKind.InTab:
      case SidePanelConnectKind.Failed:
        this.stop()
    }
  }

  /** Rust decides whether the unlocked key connects the next keyring or
   * a new key is set up for it first, as each keyring has its own. */
  async start(): Promise<void> {
    switch (SidePanelConnects.activity(this.connect)) {
      case SidePanelConnectActivity.Busy:
        return
      case SidePanelConnectActivity.Ready:
        break
    }
    const connecting = this.request.host.connectingDevice()
    switch (connecting.kind) {
      case SidePanelConnectingDeviceKind.NotUnlocked:
        return
      case SidePanelConnectingDeviceKind.Locked:
        this.failed()
        return
      case SidePanelConnectingDeviceKind.Active:
        break
    }
    this.connect = { kind: SidePanelConnectKind.Starting }
    const label = this.request.host.deviceLabel()
    const begun = await Effect.runPromise(
      Effect.result(
        Effect.tryPromise(() =>
          extensionWasmRuntime.beginKeyringConnection(label),
        ),
      ),
    )
    switch (begun._tag) {
      case 'Failure':
        this.failed()
        return
      case 'Success':
        break
    }
    switch (SidePanelConnects.step(begun.success)) {
      case SidePanelConnectStep.Pair:
        await this.pair(connecting.device)
        return
      case SidePanelConnectStep.SetUpKey:
        this.connect = SidePanelConnects.keyringKey()
        this.request.host.restartCeremony()
    }
  }

  /** The panel's own unlock or setup ceremony finished. A panel the
   * extension opened for a vault's unlock request never runs one, so it does
   * not start a connect over the page that asked. */
  unlockedInPanel(): void {
    this.unlockedHere = true
  }

  /** Right after the person unlocks or sets up the extension here with no
   * keyring connected, the connect is the only next step, so it starts at
   * once, as if the card's button were pressed: once per panel. Closing the
   * Nook tab or a failure returns the card with its button. */
  async startFirstConnect(): Promise<void> {
    if (!this.unlockedHere || this.firstConnectStarted) return
    if (
      this.request.host.connectingDevice().kind !==
      SidePanelConnectingDeviceKind.Active
    ) {
      return
    }
    this.firstConnectStarted = true
    await this.start()
  }

  /** A tab became active in the panel's window. */
  tabActivated(tabId: number): void {
    switch (this.connect.kind) {
      case SidePanelConnectKind.Starting:
        this.opening = { kind: SidePanelTabActivationKind.Seen, tabId }
        return
      case SidePanelConnectKind.Idle:
      case SidePanelConnectKind.KeyringKey:
      case SidePanelConnectKind.InTab:
      case SidePanelConnectKind.Failed: {
        const activated: Parameters<typeof SidePanelConnects.tabActivated>[0] =
          { connect: this.connect, activeTabId: tabId }
        this.connect = SidePanelConnects.tabActivated(activated)
      }
    }
  }

  async focusTab(): Promise<void> {
    switch (this.connect.kind) {
      case SidePanelConnectKind.InTab:
        break
      case SidePanelConnectKind.Idle:
      case SidePanelConnectKind.Starting:
      case SidePanelConnectKind.KeyringKey:
      case SidePanelConnectKind.Failed:
        return
    }
    this.request.host.clearAlert()
    const focused = await Effect.runPromise(
      Effect.result(this.request.runtime.focusTab(this.connect.tabId)),
    )
    switch (focused._tag) {
      case 'Success':
        return
      case 'Failure':
        this.request.host.focusFailed()
    }
  }

  /** The person did not set up the new keyring's key: drop it and end
   * the connect. */
  async cancelKeyringKey(): Promise<KeyringKeyCancelOutcome> {
    const cancelled = await Effect.runPromise(
      Effect.result(
        Effect.tryPromise(() => extensionWasmRuntime.cancelKeyringConnection()),
      ),
    )
    switch (cancelled._tag) {
      case 'Failure':
        return KeyringKeyCancelOutcome.Failed
      case 'Success':
        this.connect = { kind: SidePanelConnectKind.Idle }
        return KeyringKeyCancelOutcome.Cancelled
    }
  }

  /** The new keyring's key exists and is the unlocked one: open the
   * connect page for it. */
  keyringKeyUnlocked(unlock: DeviceProtectionUnlock): void {
    switch (this.connect.kind) {
      case SidePanelConnectKind.KeyringKey:
        break
      case SidePanelConnectKind.Idle:
      case SidePanelConnectKind.Starting:
      case SidePanelConnectKind.InTab:
      case SidePanelConnectKind.Failed:
        return
    }
    this.request.host.keyringUnlocked(unlock.device)
    void this.pair(unlock.device)
  }

  private failed(): void {
    this.sessions.end()
    this.connect = {
      kind: SidePanelConnectKind.Failed,
      failure: SidePanelConnectFailure.Start,
    }
  }

  /** Read without the narrowing an earlier assignment left. */
  private kind(): SidePanelConnectKind {
    return this.connect.kind
  }

  /** Open or reuse the one Nook tab of this window on the connect route,
   * then follow the steps its page reports; the panel stays. */
  private async pair(device: ExtensionSessionDeviceWire): Promise<void> {
    this.connect = { kind: SidePanelConnectKind.Starting }
    this.opening = { kind: SidePanelTabActivationKind.None }
    const panelWindow = this.request.host.panelWindow()
    switch (panelWindow.kind) {
      case SidePanelWindowKind.Known:
        break
      case SidePanelWindowKind.Resolving:
      case SidePanelWindowKind.Unknown:
        this.failed()
        return
    }
    const windowId = panelWindow.id
    // Named before the tab opens, so the page's port is known whenever it
    // arrives. The id only matches that port and grants nothing.
    const connectId = crypto.randomUUID()
    const listening: Parameters<typeof this.sessions.open>[0] = {
      connectId,
      windowId,
      onevent: (event) => this.follow(event),
    }
    this.sessions.open(listening)
    const pairing: SidePanelPairing = {
      device,
      deviceLabel: this.request.host.deviceLabel(),
      windowId,
      connectId,
    }
    const opened = await Effect.runPromise(
      Effect.result(this.request.runtime.beginPairing(pairing)),
    )
    // Page events may have moved the connect while the reply was awaited.
    switch (this.kind()) {
      case SidePanelConnectKind.Starting:
        break
      // The tab closed or the page failed before its id arrived.
      case SidePanelConnectKind.Idle:
      case SidePanelConnectKind.KeyringKey:
      case SidePanelConnectKind.InTab:
      case SidePanelConnectKind.Failed:
        return
    }
    switch (opened._tag) {
      case 'Success': {
        const inTab: Parameters<typeof SidePanelConnects.inTab>[0] = {
          tabId: opened.success,
          activation: this.opening,
        }
        this.connect = SidePanelConnects.inTab(inTab)
        this.sessions.tabOpened(opened.success)
        return
      }
      case 'Failure':
        this.failed()
    }
  }

  /** A step, a closed tab or a failure from the Nook tab. */
  private follow(event: SidePanelConnectEvent): void {
    const request: Parameters<typeof SidePanelConnects.advance>[0] = {
      connect: this.connect,
      event,
    }
    const advance = SidePanelConnects.advance(request)
    this.connect = advance.connect
    switch (advance.followUp) {
      case SidePanelConnectFollowUp.None:
        return
      case SidePanelConnectFollowUp.ReadVaults:
        // Approved: the new keyring shows at once.
        this.sessions.end()
        this.request.host.readVaults()
    }
  }
}
