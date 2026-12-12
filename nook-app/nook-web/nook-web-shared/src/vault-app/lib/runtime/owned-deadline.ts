enum DeadlineState {
  Idle = "idle",
  Armed = "armed",
}

type ScheduledDeadline =
  | { readonly kind: DeadlineState.Idle }
  | {
      readonly kind: DeadlineState.Armed;
      readonly handle: ReturnType<typeof setTimeout>;
    };

/** One cancellable wake-up. Further work shares the first wake-up until it fires. */
export class OwnedDeadline {
  // The browser converts timeout delays to signed 32-bit milliseconds.
  private static readonly MAX_DELAY_MS = 2_147_483_647;
  private scheduled: ScheduledDeadline = { kind: DeadlineState.Idle };

  constructor(private readonly wake: () => void) {}

  arm(delayMs: number): void {
    switch (this.scheduled.kind) {
      case DeadlineState.Armed:
        return;
      case DeadlineState.Idle:
        this.scheduled = {
          kind: DeadlineState.Armed,
          handle: setTimeout(
            () => {
              this.scheduled = { kind: DeadlineState.Idle };
              this.wake();
            },
            Math.min(OwnedDeadline.MAX_DELAY_MS, Math.ceil(delayMs)),
          ),
        };
    }
  }

  cancel(): void {
    switch (this.scheduled.kind) {
      case DeadlineState.Idle:
        return;
      case DeadlineState.Armed:
        clearTimeout(this.scheduled.handle);
        this.scheduled = { kind: DeadlineState.Idle };
    }
  }
}
