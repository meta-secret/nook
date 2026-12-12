import type {
  NookSentinelGenesisDelivery,
  NookSentinelGenesisParticipantStatus,
  SentinelGenesisPhase,
  StartSentinelGenesisArgs,
  evaluate_sentinel_policy_draft,
} from "$app-wasm";
import type { VaultState } from "$lib/vault.svelte";
import type {
  SentinelActionResult,
  SentinelGenesisDeliveryCompletionOutcome,
  SentinelGenesisFinalizationOutcome,
  SentinelGenesisParticipantResponseOutcome,
} from "$lib/vault/sentinel-genesis";
import type { SentinelDashboard } from "$lib/components/login/sentinel-dashboard-state";
import type { SentinelGenesisParticipation } from "./login-create-vault-chooser-contract";

export type SentinelDashboardSurfaceProps = {
  vault: VaultState;
  dashboard: SentinelDashboard;
  name: string;
  participantCount: number;
  threshold: number;
  status: SentinelGenesisPhase;
  request: string;
  participantResponse: string;
  participants: NookSentinelGenesisParticipantStatus[];
  deliveries: NookSentinelGenesisDelivery[];
  isBusy: boolean;
  actionBusy?: boolean;
  initiatorFingerprint: string;
  initiatorKeyLoading: boolean;
  onPrepareInitiator: () => void | Promise<void>;
  onBack: () => void;
  onStart: (args: StartSentinelGenesisArgs) => Promise<boolean>;
  onAddParticipant?: (
    args: SentinelGenesisParticipation,
  ) => Promise<SentinelActionResult<SentinelGenesisParticipantResponseOutcome>>;
  onFinalizeSentinelGenesis?: () => Promise<
    SentinelActionResult<SentinelGenesisFinalizationOutcome>
  >;
  onCompleteSentinelGenesisDelivery?: () => Promise<
    SentinelActionResult<SentinelGenesisDeliveryCompletionOutcome>
  >;
};

export type SentinelDashboardView = Pick<
  SentinelDashboardSurfaceProps,
  | "vault"
  | "name"
  | "participantCount"
  | "threshold"
  | "status"
  | "request"
  | "participants"
  | "isBusy"
  | "onBack"
> & {
  actionBusy: boolean;
  memberDeliveries: NookSentinelGenesisDelivery[];
  showDeliveries: boolean;
  policyDraft: ReturnType<typeof evaluate_sentinel_policy_draft>;
  policyValid: boolean;
  canFinalize: boolean;
  onStart: () => Promise<void>;
  onAddParticipant: NonNullable<
    SentinelDashboardSurfaceProps["onAddParticipant"]
  >;
  onFinalize: () => Promise<void>;
  onCompleteDelivery: () => Promise<void>;
};
