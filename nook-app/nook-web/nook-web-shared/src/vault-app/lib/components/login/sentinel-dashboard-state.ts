export enum SentinelDashboard {
  CardStack = "card-stack",
  Terminal = "terminal",
}

export enum SentinelDashboardChoiceKind {
  NotChosen = "not-chosen",
  Chosen = "chosen",
}

export type SentinelDashboardChoice =
  | { kind: SentinelDashboardChoiceKind.NotChosen }
  | {
      kind: SentinelDashboardChoiceKind.Chosen;
      dashboard: SentinelDashboard;
    };

export enum SentinelCardOnboardingStage {
  /** @public Used from Svelte templates; Knip cannot trace enum members there. */
  Identity = "identity",
  /** @public Used from Svelte templates; Knip cannot trace enum members there. */
  Name = "name",
  /** @public Used from Svelte templates; Knip cannot trace enum members there. */
  Policy = "policy",
  /** @public Used from Svelte templates; Knip cannot trace enum members there. */
  Roster = "roster",
  /** @public Used from Svelte templates; Knip cannot trace enum members there. */
  Build = "build",
}

export enum SentinelTerminalPolicyStep {
  /** @public Used from Svelte templates; Knip cannot trace enum members there. */
  Total = "total",
  /** @public Used from Svelte templates; Knip cannot trace enum members there. */
  Threshold = "threshold",
  /** @public Used from Svelte templates; Knip cannot trace enum members there. */
  Confirm = "confirm",
}

export enum SentinelTerminalLineTone {
  /** @public Used from Svelte templates; Knip cannot trace enum members there. */
  Muted = "muted",
  /** @public Used from Svelte templates; Knip cannot trace enum members there. */
  Success = "success",
  /** @public Used from Svelte templates; Knip cannot trace enum members there. */
  Answer = "answer",
  /** @public Used from Svelte templates; Knip cannot trace enum members there. */
  Accent = "accent",
}
