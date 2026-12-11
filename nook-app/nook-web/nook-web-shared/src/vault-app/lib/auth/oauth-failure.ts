import { OperationFailure } from "$lib/runtime/storage-failure";
import type { MessageKey, NookFailure, ProviderFailureCause } from "$app-wasm";
import { I18N_KEYS } from "../../../generated/i18n-keys";

export enum OAuthFailureKind {
  GoogleConfiguration = "googleConfiguration",
  GoogleScript = "googleScript",
  GoogleRequest = "googleRequest",
  GoogleResponse = "googleResponse",
  GoogleAccountLookup = "googleAccountLookup",
  GoogleInvalidConfiguration = "googleInvalidConfiguration",
  GoogleCancelled = "googleCancelled",
  GoogleScopeDenied = "googleScopeDenied",
  GooglePopupBlocked = "googlePopupBlocked",
  RequestInProgress = "requestInProgress",
  CloudKitScript = "cloudKitScript",
  CloudKitUnavailable = "cloudKitUnavailable",
  CloudKitAuthentication = "cloudKitAuthentication",
  ControlUnavailable = "controlUnavailable",
  TokenUnavailable = "tokenUnavailable",
  TimedOut = "timedOut",
  Cancelled = "cancelled",
  PopupBlocked = "popupBlocked",
  CleanupFailed = "cleanupFailed",
  BrowserStorage = "browserStorage",
  InvalidChallenge = "invalidChallenge",
  InvalidConfiguration = "invalidConfiguration",
  GoogleSharedSignInRequired = "googleSharedSignInRequired",
  GoogleSharedCreation = "googleSharedCreation",
  GoogleVaultFolderAmbiguous = "googleVaultFolderAmbiguous",
  GoogleVaultListing = "googleVaultListing",
  SharedLinkRequired = "sharedLinkRequired",
  SharedLocationMissing = "sharedLocationMissing",
  SharedSignInRequired = "sharedSignInRequired",
  SharedCreation = "sharedCreation",
  SharedIdentifierMissing = "sharedIdentifierMissing",
  SharedConnection = "sharedConnection",
  ProviderPersistence = "providerPersistence",
}


interface SignInRejection {
  readonly kind: OAuthFailureKind;
  readonly source: NookFailure;
}

type SignInInput = OAuthFailureKind | SignInRejection;

/** The sign-in operation and the provider or browser failure that stopped it. */
export class OAuthFailure extends OperationFailure {
  readonly kind: OAuthFailureKind;

  constructor(input: SignInInput) {
    switch (true) {
      case typeof input === "string": {
        const source: NookFailure = { kind: "signIn", detail: input };
        super(source);
        this.kind = input;
        break;
      }
      default:
        super(input.source);
        this.kind = input.kind;
        break;
    }
  }

  static accountLookup(cause: ProviderFailureCause): OAuthFailure {
    const rejection: SignInRejection = {
      kind: OAuthFailureKind.GoogleAccountLookup,
      source: {
        kind: "provider",
        detail: { request: { kind: "googleDrive", detail: "about" }, cause },
      },
    };
    return new OAuthFailure(rejection);
  }

  because<Thrown>(cause: Thrown): OAuthFailure {
    const rejection: SignInRejection = {
      kind: this.kind,
      source: OperationFailure.caught(cause).failure,
    };
    return new OAuthFailure(rejection);
  }

  get translationKey(): MessageKey {
    const operation: NookFailure = { kind: "signIn", detail: this.kind };
    const message = new OperationFailure(operation).report(I18N_KEYS.ErrorsVaultConnectionFailed);
    return this.report(message.messageKey).messageKey;
  }
}
