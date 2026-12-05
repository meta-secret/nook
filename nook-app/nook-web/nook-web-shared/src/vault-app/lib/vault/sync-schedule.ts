enum VaultSyncIntervalPhase {
  Scheduled = "scheduled",
  Stopped = "stopped",
}

type VaultSyncInterval =
  | {
      readonly kind: VaultSyncIntervalPhase.Scheduled;
      readonly timer: ReturnType<typeof setInterval>;
    }
  | { readonly kind: VaultSyncIntervalPhase.Stopped };

export enum VaultSyncTrigger {
  Periodic = "periodic",
  Resume = "resume",
}

export type SyncScheduleRequest = {
  readonly callback: (trigger?: VaultSyncTrigger) => void;
  readonly intervalMs: number;
};

/** Coalesce the event burst when a tab resumes without sliding the periodic
 * deadline. Every wake uses the same Rust-admitted tick as the interval. */
export class ActiveVaultSyncSchedule {
  private interval: VaultSyncInterval;

  private wakeTimer: ReturnType<typeof setTimeout> | false = false;

  private readonly wake = (): void => {
    if (
      this.interval.kind !== VaultSyncIntervalPhase.Scheduled ||
      this.wakeTimer !== false
    )
      return;
    this.wakeTimer = setTimeout(() => this.tick(VaultSyncTrigger.Resume), 200);
  };

  private readonly visible = (): void => {
    if (document.visibilityState === "visible") this.wake();
  };

  private readonly tick = (trigger: VaultSyncTrigger): void => {
    this.cancelWake();
    if (this.interval.kind === VaultSyncIntervalPhase.Scheduled)
      this.request.callback(trigger);
  };

  private cancelWake(): void {
    if (this.wakeTimer !== false) clearTimeout(this.wakeTimer);
    this.wakeTimer = false;
  }

  constructor(private readonly request: SyncScheduleRequest) {
    this.interval = {
      kind: VaultSyncIntervalPhase.Scheduled,
      timer: setInterval(
        () => this.tick(VaultSyncTrigger.Periodic),
        request.intervalMs,
      ),
    };
    window.addEventListener("online", this.wake);
    window.addEventListener("focus", this.wake);
    document.addEventListener("visibilitychange", this.visible);
  }

  stop(): void {
    window.removeEventListener("online", this.wake);
    window.removeEventListener("focus", this.wake);
    document.removeEventListener("visibilitychange", this.visible);
    this.cancelWake();
    const interval = this.interval;
    this.interval = { kind: VaultSyncIntervalPhase.Stopped };
    if (interval.kind === VaultSyncIntervalPhase.Scheduled)
      clearInterval(interval.timer);
  }
}
