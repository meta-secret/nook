<script lang="ts">
  import { err } from "neverthrow";
  import { SentinelGenesisPhase, evaluate_sentinel_policy_draft } from "$app-wasm";
  import type { SentinelGenesisParticipation } from "./login-create-vault-chooser-contract";
  import {
    VaultStorageFailure,
    VaultStorageFailureKind,
  } from "$lib/runtime/storage-failure";
  import SentinelCardStackDashboard from "./SentinelCardStackDashboard.svelte";
  import SentinelTerminalDashboard from "./SentinelTerminalDashboard.svelte";
  import { SentinelDashboardInteraction } from "./sentinel-dashboard-actions";
  import { SentinelDashboard } from "./sentinel-dashboard-state";
  import type { SentinelDashboardSurfaceProps } from "./sentinel-dashboard-surface-contract";

  function unavailable() {
    return Promise.resolve(err(
      new VaultStorageFailure(VaultStorageFailureKind.SentinelActionUnavailable),
    ));
  }

  let {
    vault,
    dashboard,
    name = $bindable(""),
    participantCount = $bindable(3),
    threshold = $bindable(2),
    status,
    request,
    participantResponse,
    participants,
    deliveries,
    isBusy,
    actionBusy = $bindable(false),
    initiatorFingerprint,
    initiatorKeyLoading,
    onPrepareInitiator,
    onBack,
    onStart,
    onAddParticipant = unavailable,
    onFinalizeSentinelGenesis = unavailable,
    onCompleteSentinelGenesisDelivery = unavailable,
  }: SentinelDashboardSurfaceProps = $props();

  const policyRequest = $derived<
    Parameters<typeof evaluate_sentinel_policy_draft>[0]
  >({ participants: participantCount, threshold });
  const policyDraft = $derived(evaluate_sentinel_policy_draft(policyRequest));
  const policyValid = $derived(
    name.trim().length > 0 && policyDraft.admission.kind === "accepted",
  );
  const canFinalize = $derived(
    status === SentinelGenesisPhase.ReadyToFinalize ||
      status === SentinelGenesisPhase.AwaitingCompletionCheck,
  );
  const memberDeliveries = $derived(
    deliveries.filter((delivery) => delivery.deviceId !== vault.deviceId),
  );
  const showDeliveries = $derived(
    status === SentinelGenesisPhase.DeliveringShares || deliveries.length > 0,
  );

  function setBusy(value: boolean): void {
    actionBusy = value;
  }

  function start() {
    const interaction: ConstructorParameters<typeof SentinelDashboardInteraction>[0] = {
      allowed: policyValid && !isBusy && !actionBusy,
      setBusy,
      action: async () => {
        const args: Parameters<typeof onStart>[0] = {
          label: name.trim(),
          participantCount,
          threshold,
        };
        await onStart(args);
      },
    };
    return new SentinelDashboardInteraction(interaction).execute();
  }

  async function addParticipant(args: SentinelGenesisParticipation) {
    actionBusy = true;
    try {
      return await onAddParticipant(args);
    } finally {
      actionBusy = false;
    }
  }

  function finalize() {
    const interaction: ConstructorParameters<typeof SentinelDashboardInteraction>[0] = {
      allowed: canFinalize && !isBusy && !actionBusy,
      setBusy,
      action: async () => {
        const result = await onFinalizeSentinelGenesis();
        result.mapErr((failure) => (vault.errorMsg = vault.t(failure.translationKey)));
      },
    };
    return new SentinelDashboardInteraction(interaction).execute();
  }

  async function completeDelivery() {
    const result = await onCompleteSentinelGenesisDelivery();
    result.mapErr((failure) => (vault.errorMsg = vault.t(failure.translationKey)));
  }

  const actions = {
    onStart: start,
    onAddParticipant: addParticipant,
    onFinalize: finalize,
    onCompleteDelivery: completeDelivery,
  };
</script>

{#if dashboard === SentinelDashboard.CardStack}
  <SentinelCardStackDashboard
    {...actions}
    {vault}
    {status}
    {request}
    {participants}
    {memberDeliveries}
    {showDeliveries}
    {isBusy}
    {actionBusy}
    {canFinalize}
    {policyDraft}
    {policyValid}
    {onBack}
    bind:name
    bind:participantCount
    bind:threshold
    {participantResponse}
    {initiatorFingerprint}
    {initiatorKeyLoading}
    {onPrepareInitiator}
  />
{:else}
  <SentinelTerminalDashboard
    {...actions}
    {vault}
    {status}
    {request}
    {participants}
    {memberDeliveries}
    {showDeliveries}
    {isBusy}
    {actionBusy}
    {canFinalize}
    {policyDraft}
    {policyValid}
    {onBack}
    bind:name
    bind:participantCount
    bind:threshold
  />
{/if}
