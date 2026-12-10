import { ExtensionSessionMessageType } from './extension-session-message-type'

/**
 * The service worker announces on one dedicated broadcast channel whenever
 * what the extension holds changes: a vault update or pairing imported from
 * Simple Vault, or a session unlocked. It also announces when a site tab's
 * top document starts or stops showing an authenticator setup, so the side
 * panel lists that site again. Only documents of the extension's own
 * origin share the channel, and the announcement carries nothing but its
 * kind, so an extension page that shows this state (the side panel) can
 * listen here and re-read. Runtime broadcasts and session storage are
 * avoided on purpose: both can carry other documents' data to a listener.
 */
export const VAULT_REVISION_CHANNEL = 'nook:vault-revision'

export enum VaultRevisionAnnouncement {
  Changed = 'changed',
  /** The importing identity, protection or unlock lease is changing. */
  SessionChanged = 'session-changed',
  /** A site page started or stopped showing an authenticator setup. */
  PageChanged = 'page-changed',
}

/** The part of `BroadcastChannel` the announcement uses. */
export type VaultRevisionChannel = {
  postMessage(message: VaultRevisionAnnouncement): void
}

/** The service worker's side: one long-lived channel to announce on. */
export class VaultRevisionSignal {
  constructor(private readonly channel: VaultRevisionChannel) {}

  raise(): void {
    this.channel.postMessage(VaultRevisionAnnouncement.Changed)
  }

  sessionChanged(): void {
    this.channel.postMessage(VaultRevisionAnnouncement.SessionChanged)
  }

  /** Close transient credential entry before an admitted session change begins. */
  beforeSessionRequest(type: ExtensionSessionMessageType): void {
    switch (type) {
      case ExtensionSessionMessageType.Reset:
      case ExtensionSessionMessageType.Lock:
      case ExtensionSessionMessageType.BeginIdentityConnection:
      case ExtensionSessionMessageType.CancelIdentityConnection:
      case ExtensionSessionMessageType.ActivateIdentity:
      case ExtensionSessionMessageType.JoinIdentity:
      case ExtensionSessionMessageType.BeginPasskeySetup:
      case ExtensionSessionMessageType.FinishPasskeySetup:
      case ExtensionSessionMessageType.RecoverPasskey:
      case ExtensionSessionMessageType.CreatePin:
      case ExtensionSessionMessageType.UnlockPasskey:
      case ExtensionSessionMessageType.UnlockPin:
        this.sessionChanged()
        return
      case ExtensionSessionMessageType.ClassifyGrantAuthority:
      case ExtensionSessionMessageType.MigrateAuthProviders:
      case ExtensionSessionMessageType.Status:
      case ExtensionSessionMessageType.UnlockOptions:
      case ExtensionSessionMessageType.ImportVault:
      case ExtensionSessionMessageType.ConnectIdentityVault:
      case ExtensionSessionMessageType.RefreshIdentityVaults:
      case ExtensionSessionMessageType.UpdateVault:
      case ExtensionSessionMessageType.ExportVaultEventLog:
      case ExtensionSessionMessageType.BitwardenImport:
      case ExtensionSessionMessageType.ProtonPassImport:
      case ExtensionSessionMessageType.VaultSummary:
      case ExtensionSessionMessageType.ListPasskeys:
      case ExtensionSessionMessageType.ListLogins:
      case ExtensionSessionMessageType.ListSiteSecrets:
      case ExtensionSessionMessageType.RevealLogin:
      case ExtensionSessionMessageType.RevealFocusedLogin:
      case ExtensionSessionMessageType.ListPersonalRecords:
      case ExtensionSessionMessageType.RevealPersonalFill:
      case ExtensionSessionMessageType.ListAuthenticators:
      case ExtensionSessionMessageType.AuthenticatorCode:
      case ExtensionSessionMessageType.AuthenticatorEnrollPreview:
      case ExtensionSessionMessageType.AuthenticatorEnrollCode:
      case ExtensionSessionMessageType.AuthenticatorEnrollConfirm:
      case ExtensionSessionMessageType.AuthenticatorBackupAttach:
      case ExtensionSessionMessageType.PlanLoginSave:
      case ExtensionSessionMessageType.PendingLoginSave:
      case ExtensionSessionMessageType.CommitLoginSave:
      case ExtensionSessionMessageType.DismissLoginSave:
      case ExtensionSessionMessageType.CancelPasskey:
      case ExtensionSessionMessageType.RegisterPasskey:
      case ExtensionSessionMessageType.AssertPasskey:
        return
    }
  }

  raisePageChanged(): void {
    this.channel.postMessage(VaultRevisionAnnouncement.PageChanged)
  }
}
