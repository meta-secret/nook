import { err, ok, type Result } from "neverthrow";
import { OAuthFailure, OAuthFailureKind } from "$lib/auth/oauth-failure";
import {
  ICLOUD_API_TOKEN,
  ICLOUD_CONTAINER_ID,
  ICLOUD_ENVIRONMENT,
} from "$lib/auth/icloud/config";
import {
  cloudKitRuntime,
  CloudKitHandoffStatus,
  WebAuthTokenLookupKind,
  type WebAuthTokenLookup,
} from "$lib/auth/icloud/cloudkit-runtime";

export const ICLOUD_SIGN_IN_TIMEOUT_MS = 60_000;

enum CloudKitTokenWaitMode {
  Sdk = "sdk",
  Native = "native",
  Direct = "direct",
}
enum CloudKitTokenWaitState {
  Waiting = "waiting",
  Settled = "settled",
}
type CloudKitTokenSource =
  | { readonly mode: CloudKitTokenWaitMode.Sdk }
  | { readonly mode: CloudKitTokenWaitMode.Native }
  | {
      readonly mode: CloudKitTokenWaitMode.Direct;
      readonly popup: Window;
      readonly origin: string;
    };
type CloudKitTokenWaitRequest = CloudKitTokenSource & {
  browser: typeof globalThis;
  owner: CloudKitSignInBrowser;
  timeoutMs: number;
};

type CloudKitTokenWaitOutcome = Result<string, OAuthFailure>;
type CloudKitTokenWaitCompletion = (
  tokenOutcome: CloudKitTokenWaitOutcome,
) => void;

/** Owns every listener, timer and optional popup until one terminal outcome. */
export class CloudKitTokenWait {
  private state = CloudKitTokenWaitState.Waiting;
  private readonly timeout: ReturnType<typeof setTimeout>;
  private readonly poll: ReturnType<typeof setInterval>;
  private resolve: CloudKitTokenWaitCompletion = () => {};
  readonly completion = new Promise<CloudKitTokenWaitOutcome>((resolve) => {
    this.resolve = resolve;
  });
  private readonly handoff = cloudKitRuntime.handoff;
  private readonly tokenListener = (outcome: CloudKitTokenWaitOutcome) =>
    this.finish(outcome);
  private readonly messageListener = (event: MessageEvent) => {
    switch (this.request.mode) {
      case CloudKitTokenWaitMode.Sdk:
        return;
      case CloudKitTokenWaitMode.Native:
        break;
      case CloudKitTokenWaitMode.Direct:
        switch (event.source) {
          case this.request.popup:
            break;
          default:
            return;
        }
        switch (event.origin) {
          case this.request.origin:
            break;
          default:
            return;
        }
        break;
    }
    const data: unknown = event.data;
    const token = this.request.owner.webAuthTokenFromMessageData(data);
    switch (token.kind) {
      case WebAuthTokenLookupKind.Unavailable:
        return;
      case WebAuthTokenLookupKind.Available:
        this.handoff.receive(token);
    }
  };
  constructor(private readonly request: CloudKitTokenWaitRequest) {
    this.timeout = setTimeout(
      () => this.finish(err(new OAuthFailure(OAuthFailureKind.TimedOut))),
      request.timeoutMs,
    );
    this.poll = setInterval(() => this.observe(), 500);
    switch (request.mode) {
      case CloudKitTokenWaitMode.Sdk:
        break;
      case CloudKitTokenWaitMode.Direct:
      case CloudKitTokenWaitMode.Native:
        try {
          request.browser.window.addEventListener(
            "message",
            this.messageListener,
          );
        } catch {
          this.finish(
            err(new OAuthFailure(OAuthFailureKind.CloudKitAuthentication)),
          );
          return;
        }
    }
    this.handoff.addTokenListener(this.tokenListener);
    this.observe();
  }
  private observe(): void {
    if (this.state === CloudKitTokenWaitState.Settled) return;
    let popupClosed: boolean;
    try {
      switch (this.request.mode) {
        case CloudKitTokenWaitMode.Sdk:
        case CloudKitTokenWaitMode.Native:
          popupClosed = false;
          break;
        case CloudKitTokenWaitMode.Direct:
          popupClosed = this.request.popup.closed;
      }
    } catch {
      this.finish(
        err(new OAuthFailure(OAuthFailureKind.CloudKitAuthentication)),
      );
      return;
    }
    if (popupClosed) {
      this.finish(err(new OAuthFailure(OAuthFailureKind.Cancelled)));
      return;
    }
    const token = this.request.owner.readWebAuthToken();
    if (token.isErr()) this.finish(err(token.error));
    else if (token.value.kind === WebAuthTokenLookupKind.Available)
      this.finish(ok(token.value.token));
  }
  private finish(outcome: CloudKitTokenWaitOutcome): void {
    if (this.state === CloudKitTokenWaitState.Settled) return;
    this.state = CloudKitTokenWaitState.Settled;
    clearTimeout(this.timeout);
    clearInterval(this.poll);
    this.handoff.removeTokenListener(this.tokenListener);
    let terminalOutcome = outcome;
    try {
      this.request.browser.window.removeEventListener(
        "message",
        this.messageListener,
      );
    } catch {
      terminalOutcome = err(new OAuthFailure(OAuthFailureKind.CleanupFailed));
    }
    try {
      switch (this.request.mode) {
        case CloudKitTokenWaitMode.Sdk:
        case CloudKitTokenWaitMode.Native:
          break;
        case CloudKitTokenWaitMode.Direct:
          this.request.popup.close();
      }
    } catch {
      terminalOutcome = err(new OAuthFailure(OAuthFailureKind.CleanupFailed));
    }
    this.resolve(terminalOutcome);
  }
  cancel(): void {
    this.finish(err(new OAuthFailure(OAuthFailureKind.Cancelled)));
  }
}

/** Browser I/O admission and ownership of each CloudKit token wait. */
class CloudKitSignInBrowser {
  constructor(private readonly browser: typeof globalThis) {}
  readWebAuthToken(): Result<WebAuthTokenLookup, OAuthFailure> {
    const handoff = cloudKitRuntime.handoff;
    switch (handoff.status) {
      case CloudKitHandoffStatus.Released:
        return ok(handoff.current);
      case CloudKitHandoffStatus.Active:
        break;
    }
    switch (handoff.current.kind) {
      case WebAuthTokenLookupKind.Available:
        return ok(handoff.current);
      case WebAuthTokenLookupKind.Unavailable:
        break;
    }
    try {
      for (const part of this.browser.document.cookie.split(";")) {
        const trimmed = part.trim();
        if (!trimmed.startsWith("ckWebAuthToken")) continue;
        const eq = trimmed.indexOf("=");
        if (eq === -1) continue;
        const value = trimmed.slice(eq + 1);
        if (value) {
          const token: WebAuthTokenLookup = {
            kind: WebAuthTokenLookupKind.Available,
            token: decodeURIComponent(value),
          };
          return ok(token);
        }
      }
    } catch {
      return err(new OAuthFailure(OAuthFailureKind.BrowserStorage));
    }
    return ok(handoff.current);
  }
  startSdkWebAuthTokenWait(
    timeoutMs = ICLOUD_SIGN_IN_TIMEOUT_MS,
  ): CloudKitTokenWait {
    const request: CloudKitTokenWaitRequest = {
      browser: this.browser,
      owner: this,
      timeoutMs,
      mode: CloudKitTokenWaitMode.Sdk,
    };
    return new CloudKitTokenWait(request);
  }
  startNativeCloudKitWebAuthTokenWait(
    timeoutMs = ICLOUD_SIGN_IN_TIMEOUT_MS,
  ): CloudKitTokenWait {
    const request: CloudKitTokenWaitRequest = {
      browser: this.browser,
      owner: this,
      timeoutMs,
      mode: CloudKitTokenWaitMode.Native,
    };
    return new CloudKitTokenWait(request);
  }
  private async fetchCloudKitWebAuthChallenge(): Promise<
    Result<string, OAuthFailure>
  > {
    const container = encodeURIComponent(ICLOUD_CONTAINER_ID);
    const environment = encodeURIComponent(ICLOUD_ENVIRONMENT);
    const apiToken = encodeURIComponent(ICLOUD_API_TOKEN);
    let value: unknown;
    try {
      const headers: HeadersInit = { Accept: "application/json" };
      const requestInit: RequestInit = { method: "GET", headers };
      const response = await fetch(
        `https://api.apple-cloudkit.com/database/1/${container}/${environment}/public/users/current?ckAPIToken=${apiToken}`,
        requestInit,
      );
      value = await response.json();
    } catch {
      return err(new OAuthFailure(OAuthFailureKind.InvalidChallenge));
    }
    if (
      !value ||
      typeof value !== "object" ||
      !("serverErrorCode" in value) ||
      value.serverErrorCode !== "AUTHENTICATION_REQUIRED" ||
      !("redirectURL" in value) ||
      typeof value.redirectURL !== "string" ||
      !value.redirectURL
    )
      return err(new OAuthFailure(OAuthFailureKind.InvalidChallenge));
    return ok(value.redirectURL);
  }
  webAuthTokenFromMessageData(data: unknown): WebAuthTokenLookup {
    if (typeof data === "string") {
      let decoded: unknown;
      try {
        decoded = JSON.parse(data);
      } catch {
        return { kind: WebAuthTokenLookupKind.Unavailable };
      }
      return this.webAuthTokenFromMessageData(decoded);
    }
    if (!data || typeof data !== "object")
      return { kind: WebAuthTokenLookupKind.Unavailable };
    for (const key of [
      "ckWebAuthToken",
      "webAuthToken",
      "authToken",
      "token",
    ]) {
      const candidate =
        key === "ckWebAuthToken" && "ckWebAuthToken" in data
          ? data.ckWebAuthToken
          : key === "webAuthToken" && "webAuthToken" in data
            ? data.webAuthToken
            : key === "authToken" && "authToken" in data
              ? data.authToken
              : key === "token" && "token" in data
                ? data.token
                : false;
      if (typeof candidate === "string" && candidate.trim())
        return {
          kind: WebAuthTokenLookupKind.Available,
          token: candidate.trim(),
        };
    }
    return { kind: WebAuthTokenLookupKind.Unavailable };
  }
  async requestDirectCloudKitWebAuthToken(
    timeoutMs = ICLOUD_SIGN_IN_TIMEOUT_MS,
  ): Promise<Result<string, OAuthFailure>> {
    const handoff = cloudKitRuntime.handoff;
    const challenge = await this.fetchCloudKitWebAuthChallenge();
    switch (handoff.status) {
      case CloudKitHandoffStatus.Released:
        return err(new OAuthFailure(OAuthFailureKind.Cancelled));
      case CloudKitHandoffStatus.Active:
        break;
    }
    if (challenge.isErr()) return err(challenge.error);
    let origin: string;
    try {
      origin = new URL(challenge.value).origin;
    } catch {
      return err(new OAuthFailure(OAuthFailureKind.InvalidChallenge));
    }
    let opened: ReturnType<Window["open"]>;
    try {
      opened = this.browser.window.open(
        challenge.value,
        "nook-icloud-auth",
        "popup,width=520,height=720",
      );
    } catch {
      return err(new OAuthFailure(OAuthFailureKind.PopupBlocked));
    }
    if (!opened) return err(new OAuthFailure(OAuthFailureKind.PopupBlocked));
    const request: CloudKitTokenWaitRequest = {
      browser: this.browser,
      owner: this,
      timeoutMs,
      mode: CloudKitTokenWaitMode.Direct,
      popup: opened,
      origin,
    };
    const wait = new CloudKitTokenWait(request);
    return wait.completion;
  }
}
export const cloudKitSignInBrowser = new CloudKitSignInBrowser(globalThis);
