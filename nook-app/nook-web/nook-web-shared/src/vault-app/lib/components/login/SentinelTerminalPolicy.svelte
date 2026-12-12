<script lang="ts">
  import { KeyRound } from "@lucide/svelte";
  import { I18N_KEYS } from "../../../../generated/i18n-keys";
  import { Button } from "$lib/components/ui/button";
  import { SentinelTerminalPolicyStep } from "./sentinel-dashboard-state";
  import type { SentinelDashboardView } from "./sentinel-dashboard-surface-contract";

  type ChoiceAttributes = { "data-testid"?: string };

  let {
    vault,
    policyStep,
    policyDraft,
    participantCount,
    threshold,
    disabled,
    chooseTotal,
    chooseThreshold,
    onStart,
  }: Pick<SentinelDashboardView,
    "vault" | "policyDraft" | "participantCount" | "threshold" | "onStart"
  > & {
    policyStep: SentinelTerminalPolicyStep;
    disabled: boolean;
    chooseTotal: (value: number) => void;
    chooseThreshold: (value: number) => void;
  } = $props();
</script>

{#if policyStep === SentinelTerminalPolicyStep.Total}
  <p>
    <span class="text-terminal">?</span>
    {vault.t(I18N_KEYS.LoginSentinelTerminalTotalQuestion)}
  </p>
  <div class="mt-3 flex flex-wrap gap-2">
    {#each policyDraft.participantChoices as choice (choice)}
      {@const selected = choice === participantCount}
      {@const attributes: ChoiceAttributes = {
        ...(selected && { "data-testid": "sentinel-genesis-participant-count" }),
      }}
      <Button
        variant="terminal"
        {...attributes}
        class={[
          selected && "border-terminal bg-secondary text-foreground",
          !selected && "border-border text-muted-foreground",
        ]}
        data-participant-count={choice}
        onclick={() => chooseTotal(choice)}
      >
        ❯ {choice} {vault.t(I18N_KEYS.LoginSentinelTerminalDevices)}
      </Button>
    {/each}
  </div>
{:else if policyStep === SentinelTerminalPolicyStep.Threshold}
  <p>
    <span class="text-terminal">?</span>
    {vault.t(I18N_KEYS.LoginSentinelTerminalThresholdQuestion)}
  </p>
  <div class="mt-3 flex flex-wrap gap-2">
    {#each policyDraft.thresholdChoices as choice (choice)}
      {@const selected = choice === threshold}
      {@const attributes: ChoiceAttributes = {
        ...(selected && { "data-testid": "sentinel-genesis-threshold" }),
      }}
      {@const thresholdLabel: Parameters<typeof vault.t>[0] = {
        key: I18N_KEYS.DevicesAccessVerifiedOfTotal,
        replacements: { verified: String(choice), total: String(participantCount) },
      }}
      <Button
        variant="terminal"
        {...attributes}
        class={[
          selected && "border-terminal bg-secondary text-foreground",
          !selected && "border-border text-muted-foreground",
        ]}
        onclick={() => chooseThreshold(choice)}
      >
        ❯ {vault.t(thresholdLabel)}
      </Button>
    {/each}
  </div>
{:else}
  <div class="flex flex-wrap items-center justify-between gap-4">
    <p>
      <span class="text-terminal">?</span>
      {vault.t(I18N_KEYS.LoginSentinelTerminalStartQuestion)}
    </p>
    <Button
      variant="terminal"
      class="flex items-center gap-2 border-terminal bg-secondary px-5 py-3 text-foreground disabled:opacity-30"
      data-testid="sentinel-genesis-start"
      {disabled}
      onclick={() => void onStart()}
    >
      <KeyRound class="size-4" />
      {vault.t(I18N_KEYS.LoginSentinelGenesisStart)}
    </Button>
  </div>
{/if}
