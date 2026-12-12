import type {
  SentinelDashboardSurfaceProps,
  SentinelDashboardView,
} from "./sentinel-dashboard-surface-contract";

export type SentinelCardStackProperties = SentinelDashboardView &
  Pick<
    SentinelDashboardSurfaceProps,
    | "participantResponse"
    | "initiatorFingerprint"
    | "initiatorKeyLoading"
    | "onPrepareInitiator"
  >;
