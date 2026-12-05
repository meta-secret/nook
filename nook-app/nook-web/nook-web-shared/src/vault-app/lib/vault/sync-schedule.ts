import { browserLogRuntime } from "$lib/runtime/log";

const log = browserLogRuntime.createLogger("vault-sync");

export enum VaultSyncTrigger {
  Periodic = "periodic",
  Resume = "resume",
}

export enum VaultSyncTick {
  Busy = "busy",
  Started = "started",
  Skipped = "skipped",
}

export type VaultSyncAvailability = {
  readonly localOnly?: () => boolean;
};

export type SyncScheduleRequest = VaultSyncAvailability & {
  readonly callback: (trigger?: VaultSyncTrigger) => void | VaultSyncTick;
  readonly intervalMs: number;
  readonly nextIdleInterval?: (currentMs: number) => number;
  readonly storeId?: string;
};

/** One ordinary deadline per session. Hints can only bring it forward.
 * Extending it requires a complete, unchanged read from this same turn. */
export class ActiveVaultSyncSchedule {
  private periodic: ReturnType<typeof setTimeout> | false = false;
  private wakeTimer: ReturnType<typeof setTimeout> | false = false;
  private deadline = 0;
  private idleInterval: number;
  private pollInterval = 0;
  private generation = 0;
  private busyDelay = 500;
  private stopped = false;
  private readonly channel: BroadcastChannel | false;

  static available(request: VaultSyncAvailability): boolean {
    return (
      document.visibilityState !== "hidden" &&
      (navigator.onLine !== false || request.localOnly?.() === true)
    );
  }

  constructor(private readonly request: SyncScheduleRequest) {
    this.idleInterval = request.intervalMs;
    this.channel = this.listen(request.storeId);
    if (ActiveVaultSyncSchedule.available(request))
      this.arm(request.intervalMs);
    window.addEventListener("online", this.resume);
    window.addEventListener("offline", this.availabilityChanged);
    window.addEventListener("focus", this.resume);
    document.addEventListener("visibilitychange", this.availabilityChanged);
  }

  private listen(storeId?: string): BroadcastChannel | false {
    if (!storeId || !("BroadcastChannel" in window)) return false;
    try {
      const channel = new window.BroadcastChannel(`nook-vault-sync:${storeId}`);
      channel.onmessage = (event: MessageEvent<string>) => {
        if (event.data === "changed") this.resume();
      };
      return channel;
    } catch {
      log.warn("vault sync peer channel unavailable");
      return false;
    }
  }

  localChange(): void {
    if (this.stopped) return;
    this.resetCadence();
  }

  notifyPeers(): void {
    if (this.stopped) return;
    if (this.channel) {
      try {
        this.channel.postMessage("changed");
      } catch {
        log.warn("vault sync peer hint could not be sent");
      }
    }
  }

  private arm(delay: number): void {
    if (this.periodic !== false) clearTimeout(this.periodic);
    this.deadline = performance.now() + delay;
    this.periodic = setTimeout(this.poll, delay);
  }

  private readonly poll = (): void => {
    this.periodic = false;
    if (this.stopped || !ActiveVaultSyncSchedule.available(this.request))
      return;
    this.generation++;
    // A skipped, failed, changed or slow read always leaves a base check due.
    this.pollInterval = this.idleInterval;
    this.idleInterval = this.request.intervalMs;
    this.arm(this.request.intervalMs);
    if (this.request.callback(VaultSyncTrigger.Periodic) !== VaultSyncTick.Busy)
      this.cancelWake();
  };

  /** Capture before the first provider await, invoke only on verified idle. */
  idleConfirmation(): () => void {
    const generation = this.generation;
    const previous = this.pollInterval;
    return () => {
      if (
        !previous ||
        this.stopped ||
        generation !== this.generation ||
        this.periodic === false ||
        !this.request.nextIdleInterval
      )
        return;
      this.idleInterval = this.request.nextIdleInterval(previous);
      const remaining = this.deadline - performance.now();
      this.arm(remaining + this.idleInterval - this.request.intervalMs);
    };
  }

  private resetCadence(): void {
    this.generation++;
    this.pollInterval = 0;
    this.idleInterval = this.request.intervalMs;
    if (
      ActiveVaultSyncSchedule.available(this.request) &&
      (this.periodic === false ||
        this.deadline > performance.now() + this.idleInterval)
    )
      this.arm(this.idleInterval);
  }

  private readonly resume = (): void => {
    if (
      this.stopped ||
      this.wakeTimer !== false ||
      !ActiveVaultSyncSchedule.available(this.request)
    )
      return;
    this.resetCadence();
    this.busyDelay = 500;
    this.wakeTimer = setTimeout(this.wake, 200);
  };

  private readonly wake = (): void => {
    this.wakeTimer = false;
    if (this.stopped || !ActiveVaultSyncSchedule.available(this.request))
      return;
    if (
      this.request.callback(VaultSyncTrigger.Resume) === VaultSyncTick.Busy &&
      this.busyDelay <= 2000 &&
      !this.stopped
    ) {
      this.wakeTimer = setTimeout(this.wake, this.busyDelay);
      this.busyDelay *= 2;
    }
  };

  private readonly availabilityChanged = (): void => {
    if (ActiveVaultSyncSchedule.available(this.request)) this.resume();
    else this.suspend();
  };

  private cancelWake(): void {
    if (this.wakeTimer !== false) clearTimeout(this.wakeTimer);
    this.wakeTimer = false;
  }

  private suspend(): void {
    this.generation++;
    this.cancelWake();
    if (this.periodic !== false) clearTimeout(this.periodic);
    this.periodic = false;
  }

  stop(): void {
    if (this.stopped) return;
    this.stopped = true;
    window.removeEventListener("online", this.resume);
    window.removeEventListener("offline", this.availabilityChanged);
    window.removeEventListener("focus", this.resume);
    document.removeEventListener("visibilitychange", this.availabilityChanged);
    this.suspend();
    if (this.channel) this.channel.close();
  }
}
