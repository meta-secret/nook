import { OwnedDeadline } from "$lib/runtime/owned-deadline";

/** Browser activity lifetime for one unlocked vault interaction. */
const ACTIVITY_EVENTS = [
  "pointerdown",
  "keydown",
  "touchstart",
  "scroll",
  "click",
] as const;

export enum VaultIdleWarningKind {
  Disabled = "disabled",
  Enabled = "enabled",
}

export type VaultIdleWarning =
  | { readonly kind: VaultIdleWarningKind.Disabled }
  | {
      readonly kind: VaultIdleWarningKind.Enabled;
      readonly leadMs: number;
      readonly notify: () => void;
    };

export type VaultIdleSessionTrackerConfiguration = {
  readonly timeoutMs: number;
  readonly warning: VaultIdleWarning;
  readonly onExpire: () => void;
};

enum SessionStateKind {
  Stopped = "stopped",
  Tracking = "tracking",
  Warned = "warned",
}

type ActiveVaultIdleSessionRequest = {
  readonly configuration: VaultIdleSessionTrackerConfiguration;
  readonly activityDocument: Document;
};

const PASSIVE_ACTIVITY_LISTENER_OPTIONS: AddEventListenerOptions = {
  passive: true,
};

export class ActiveVaultIdleSession {
  private state = SessionStateKind.Tracking;
  private readonly deadline = new OwnedDeadline(() => this.wake());
  private lastActivity = performance.now();
  private lastWallTime = Date.now();
  private readonly configuration: VaultIdleSessionTrackerConfiguration;
  private readonly activityDocument: Document;
  private readonly warning: VaultIdleWarning;

  constructor(request: ActiveVaultIdleSessionRequest) {
    this.configuration = request.configuration;
    this.activityDocument = request.activityDocument;
    this.warning = this.activeWarning();
    for (const event of ACTIVITY_EVENTS) {
      this.activityDocument.addEventListener(
        event,
        this.onActivity,
        PASSIVE_ACTIVITY_LISTENER_OPTIONS,
      );
    }
    this.activityDocument.addEventListener(
      "visibilitychange",
      this.onVisibility,
    );
    this.schedule(this.configuration.timeoutMs);
  }

  private activeWarning(): VaultIdleWarning {
    const { warning, timeoutMs } = this.configuration;
    switch (warning.kind) {
      case VaultIdleWarningKind.Disabled:
        return warning;
      case VaultIdleWarningKind.Enabled:
        switch (warning.leadMs > 0 && warning.leadMs < timeoutMs) {
          case true:
            return warning;
          case false:
            return { kind: VaultIdleWarningKind.Disabled };
        }
    }
  }

  // Some monotonic clocks pause during sleep. A wall-clock rollback must
  // never buy more unlocked time either.
  private remainingMs(): number {
    const elapsed = Math.max(
      performance.now() - this.lastActivity,
      Date.now() - this.lastWallTime,
    );
    return Math.max(0, this.configuration.timeoutMs - elapsed);
  }

  private schedule(remainingMs: number): void {
    switch (this.warning.kind) {
      case VaultIdleWarningKind.Disabled:
        return this.deadline.arm(remainingMs);
      case VaultIdleWarningKind.Enabled: {
        const untilWarning = Math.max(0, remainingMs - this.warning.leadMs);
        switch (untilWarning) {
          case 0:
            // Arm first: a callback may stop or renew the session, or throw.
            this.state = SessionStateKind.Warned;
            this.deadline.arm(remainingMs);
            this.warning.notify();
            return;
          default:
            return this.deadline.arm(untilWarning);
        }
      }
    }
  }

  private wake(): void {
    const remaining = this.remainingMs();
    switch (remaining) {
      case 0:
        return this.expire();
    }
    switch (this.state) {
      case SessionStateKind.Stopped:
        return;
      case SessionStateKind.Tracking:
        return this.schedule(remaining);
      case SessionStateKind.Warned:
        return this.deadline.arm(remaining);
    }
  }

  private expire(): void {
    switch (this.state) {
      case SessionStateKind.Stopped:
        return;
      case SessionStateKind.Tracking:
      case SessionStateKind.Warned:
        this.stop();
        this.configuration.onExpire();
    }
  }

  private readonly onActivity = (): void => this.recordActivity();

  private readonly onVisibility = (): void => {
    switch (this.activityDocument.visibilityState) {
      case "hidden":
        return;
      case "visible":
        this.deadline.cancel();
        this.wake();
    }
  };

  recordActivity(): void {
    switch (this.state) {
      case SessionStateKind.Stopped:
        return;
      case SessionStateKind.Tracking:
        break;
      case SessionStateKind.Warned:
        this.deadline.cancel();
        break;
    }
    // A delayed browser timer must not let the first input after expiry
    // silently renew an already overdue session.
    switch (this.remainingMs()) {
      case 0:
        return this.expire();
    }
    this.lastActivity = performance.now();
    this.lastWallTime = Date.now();
    this.state = SessionStateKind.Tracking;
    this.schedule(this.configuration.timeoutMs);
  }

  stop(): void {
    this.deadline.cancel();
    this.state = SessionStateKind.Stopped;
    for (const event of ACTIVITY_EVENTS) {
      this.activityDocument.removeEventListener(event, this.onActivity);
    }
    this.activityDocument.removeEventListener(
      "visibilitychange",
      this.onVisibility,
    );
  }
}

export enum VaultIdleSessionStartKind {
  Unavailable = "unavailable",
  Tracking = "tracking",
}
export type VaultIdleSessionStart =
  | { kind: VaultIdleSessionStartKind.Unavailable }
  | {
      kind: VaultIdleSessionStartKind.Tracking;
      session: ActiveVaultIdleSession;
    };

/** Reusable configuration owns no listeners and cannot record activity. */
export class VaultIdleSessionTracker {
  constructor(
    private readonly configuration: VaultIdleSessionTrackerConfiguration,
  ) {}
  start(): VaultIdleSessionStart {
    if (!("document" in globalThis))
      return { kind: VaultIdleSessionStartKind.Unavailable };
    const sessionRequest: ActiveVaultIdleSessionRequest = {
      configuration: this.configuration,
      activityDocument: document,
    };
    return {
      kind: VaultIdleSessionStartKind.Tracking,
      session: new ActiveVaultIdleSession(sessionRequest),
    };
  }
}
