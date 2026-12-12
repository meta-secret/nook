<script lang="ts">
  import { Button } from "$lib/components/ui/button";
  import { Label } from "$lib/components/ui/label";
  import { Textarea } from "$lib/components/ui/textarea";
  import type {
    SentinelActionResult,
    SentinelGenesisDeliveryCompletionOutcome,
    SentinelGenesisFinalizationOutcome,
    SentinelGenesisParticipantResponseOutcome,
  } from "$lib/vault/sentinel-genesis";
  import { I18N_KEYS } from "../../../../generated/i18n-keys";
  import {
    Check,
    Copy,
    KeyRound,
    RefreshCw,
    Terminal,
  } from "@lucide/svelte";
  import BackButton from "$lib/components/workspace/BackButton.svelte";
  import { tick } from "svelte";
  import SentinelDeliveryCopy from "./SentinelDeliveryCopy.svelte";
  import EnrollmentQrCode from "$lib/components/EnrollmentQrCode.svelte";
  import {
    SentinelRequestClipboard,
    SentinelDashboardInteraction,
  } from "$lib/components/login/sentinel-dashboard-actions";
  import {
    SentinelTerminalLineTone,
    SentinelTerminalPolicyStep,
  } from "$lib/components/login/sentinel-dashboard-state";
  import type { VaultState } from "$lib/vault.svelte";
  import {
    SentinelGenesisPhase,
    evaluate_sentinel_policy_draft,
    sentinel_genesis_phase_translation_key,
    sentinel_terminal_phase_label,
    type NookSentinelGenesisDelivery,
    type NookSentinelGenesisParticipantStatus,
    type StartSentinelGenesisArgs,
  } from "$app-wasm";

  type Line = { text: string; tone: SentinelTerminalLineTone };

  let {
    vault,
    name = $bindable(""),
    participantCount = $bindable(3),
    threshold = $bindable(2),
    status,
    request,
    participants,
    deliveries,
    isBusy,
    onBack,
    onStart,
    onAddParticipant,
    onFinalize,
    onCompleteDelivery,
  }: {
    vault: VaultState;
    name: string;
    participantCount: number;
    threshold: number;
    status: SentinelGenesisPhase;
    request: string;
    participants: NookSentinelGenesisParticipantStatus[];
    deliveries: NookSentinelGenesisDelivery[];
    isBusy: boolean;
    onBack: () => void;
    onStart: (args: StartSentinelGenesisArgs) => Promise<boolean>;
    onAddParticipant: (
      payload: string,
    ) => Promise<
      SentinelActionResult<SentinelGenesisParticipantResponseOutcome>
    >;
    onFinalize: () => Promise<
      SentinelActionResult<SentinelGenesisFinalizationOutcome>
    >;
    onCompleteDelivery: () => Promise<
      SentinelActionResult<SentinelGenesisDeliveryCompletionOutcome>
    >;
  } = $props();

  let policyStep = $state<SentinelTerminalPolicyStep>(
    SentinelTerminalPolicyStep.Total,
  );
  let response = $state("");
  let actionBusy = $state(false);
  let copied = $state(false);
  let outputElement = $state<HTMLDivElement>();

  const canFinalize = $derived(
    status === SentinelGenesisPhase.ReadyToFinalize ||
      status === SentinelGenesisPhase.AwaitingCompletionCheck,
  );

  function finalize() {
    const action: ConstructorParameters<
      typeof SentinelDashboardInteraction
    >[0] = {
      allowed: canFinalize && !isBusy && !actionBusy,
      setBusy: (value) => (actionBusy = value),
      action: async () => {
        const finalized = await onFinalize();
        if (finalized.isErr())
          vault.errorMsg = vault.t(finalized.error.translationKey);
      },
    };
    return new SentinelDashboardInteraction(action).execute();
  }

  const memberDeliveries = $derived(
    deliveries.filter((delivery) => delivery.deviceId !== vault.deviceId),
  );
  const policyRequest = $derived<
    Parameters<typeof evaluate_sentinel_policy_draft>[0]
  >({ participants: participantCount, threshold });
  const policyDraft = $derived(evaluate_sentinel_policy_draft(policyRequest));
  const policyValid = $derived(
    name.trim().length > 0 && policyDraft.admission.kind === "accepted",
  );
  const rosterCount = $derived(Math.max(1, participants.length));
  const workflowStage = $derived(
    status === SentinelGenesisPhase.DeliveringShares ||
      status === SentinelGenesisPhase.Complete
      ? 5
      : canFinalize
        ? 4
        : status === SentinelGenesisPhase.CollectingParticipants
          ? 3
          : policyStep === SentinelTerminalPolicyStep.Total ||
              policyStep === SentinelTerminalPolicyStep.Threshold
            ? 2
            : 3,
  );
  const vaultNameLine = $derived<Parameters<typeof vault.t>[0]>({
    key: I18N_KEYS.LoginSentinelTerminalVaultLine,
    replacements: { name },
  });
  const phaseLine = $derived<Parameters<typeof vault.t>[0]>({
    key: I18N_KEYS.LoginSentinelTerminalPhaseLine,
    replacements: { phase: sentinel_terminal_phase_label(vault.t(sentinel_genesis_phase_translation_key(status))) },
  });
  const policyLines = $derived<Line[]>([
    {
      text: "NOOK SENTINEL INIT v0.3.0",
      tone: SentinelTerminalLineTone.Accent,
    },
    {
      text: vault.t(I18N_KEYS.LoginSentinelTerminalGuided),
      tone: SentinelTerminalLineTone.Muted,
    },
    {
      text: vault.t(I18N_KEYS.LoginSentinelTerminalDeviceIncluded),
      tone: SentinelTerminalLineTone.Success,
    },
    {
      text: vault.t(vaultNameLine),
      tone: SentinelTerminalLineTone.Answer,
    },
    {
      text:
        status === SentinelGenesisPhase.Inactive
          ? vault.t(I18N_KEYS.LoginSentinelTerminalDraftNotice)
          : vault.t(phaseLine),
      tone: SentinelTerminalLineTone.Muted,
    },
  ]);

  async function scrollOutput() {
    await tick();
    if (outputElement) outputElement.scrollTop = outputElement.scrollHeight;
  }

  function chooseTotal(value: number) {
    participantCount = value;
    const request: Parameters<typeof evaluate_sentinel_policy_draft>[0] = {
      participants: value,
      threshold,
    };
    const choices = evaluate_sentinel_policy_draft(request).thresholdChoices;
    if (!choices.includes(threshold)) {
      const lastChoice = choices[choices.length - 1];
      if (lastChoice) threshold = lastChoice;
    }
    policyStep = SentinelTerminalPolicyStep.Threshold;
    void scrollOutput();
  }

  function chooseThreshold(value: number) {
    threshold = value;
    policyStep = SentinelTerminalPolicyStep.Confirm;
    void scrollOutput();
  }

  async function start() {
    if (!policyValid || isBusy || actionBusy) return;
    actionBusy = true;
    try {
      const onStartArgs: Parameters<typeof onStart>[0] = {
        label: name.trim(),
        participantCount,
        threshold,
      };
      await onStart(onStartArgs);
    } finally {
      actionBusy = false;
    }
  }

  async function addParticipant() {
    const payload = response.trim();
    if (!payload || isBusy || actionBusy) return;
    actionBusy = true;
    try {
      const added = await onAddParticipant(payload);
      if (added.isErr()) {
        vault.errorMsg = vault.t(added.error.translationKey);
        return;
      }
      if (response.trim() === payload) response = "";
    } finally {
      actionBusy = false;
    }
  }
</script>

<div
  class="min-h-screen bg-background p-4 pt-20 font-mono text-terminal sm:p-10 sm:pt-24"
  data-testid="sentinel-terminal-dashboard"
  data-sentinel-dashboard-focus
  tabindex="-1"
>
  {#if status === SentinelGenesisPhase.Inactive}
    <div class="fixed top-5 left-5 z-50 sm:left-10">
      <BackButton
        label={vault.t(I18N_KEYS.LoginSentinelDashboardChange)}
        testId="sentinel-dashboard-back"
        {onBack}
      />
    </div>
  {/if}

  <section
    {...status === SentinelGenesisPhase.Inactive
      ? { "data-testid": "sentinel-genesis-policy-step" }
      : {}}
    class="mx-auto max-w-6xl overflow-hidden rounded-xl border border-border bg-card shadow-[0_0_80px_color-mix(in_srgb,var(--terminal)_8%,transparent)]"
  >
    <header
      class="flex items-center justify-between border-b border-border bg-card px-5 py-3 text-xs"
    >
      <div class="flex gap-2">
        <span class="size-3 rounded-full bg-[#ff5f57]"></span>
        <span class="size-3 rounded-full bg-[#febc2e]"></span>
        <span class="size-3 rounded-full bg-[#28c840]"></span>
      </div>
      <span>nook://sentinel/genesis — guided setup</span>
      <span>SLIP_0039</span>
    </header>

    <div class="grid min-h-[44rem] lg:grid-cols-[1fr_18rem]">
      <div class="flex min-w-0 flex-col border-border lg:border-r">
        <div
          class="flex items-center gap-3 border-b border-border px-6 py-5 text-muted-foreground"
        >
          <Terminal class="size-5" />
          <span>INTERACTIVE GENESIS / SESSION 0x7F21</span>
        </div>
        <div
          bind:this={outputElement}
          class="min-h-[39rem] flex-1 overflow-y-auto p-6 text-sm leading-7 sm:p-8"
          aria-live="polite"
        >
          {#each policyLines as line, index (index)}
            <p
              class:mt-3={line.tone === SentinelTerminalLineTone.Answer}
              class:text-foreground={line.tone ===
                SentinelTerminalLineTone.Answer}
              class:text-terminal={line.tone ===
                SentinelTerminalLineTone.Success}
              class:text-warning={line.tone ===
                SentinelTerminalLineTone.Accent}
              class:text-muted-foreground={line.tone ===
                SentinelTerminalLineTone.Muted}
              class="whitespace-pre-wrap"
            >
              {line.text}
            </p>
          {/each}

          {#if status === SentinelGenesisPhase.Inactive && policyStep === SentinelTerminalPolicyStep.Confirm}
            <div class="mt-7 border border-dim bg-background p-5">
              <p class="text-warning">REVIEW GENESIS</p>
              <p class="mt-3">{name} · {threshold}-of-{participantCount}</p>
              <p class="text-muted-foreground">
                {vault.t(I18N_KEYS.LoginSentinelTerminalParticipantOne)}
              </p>
            </div>
          {:else if status !== SentinelGenesisPhase.Inactive && status !== SentinelGenesisPhase.AwaitingCompletionCheck}
            <div
              class="mt-7 space-y-5 border border-dim bg-background p-5"
              data-testid="sentinel-genesis-ceremony-step"
            >
              <div class="flex items-center justify-between gap-4">
                <p class="text-warning">
                  {vault.t(I18N_KEYS.LoginSentinelGenesisRequestTitle)}
                </p>
                <span data-testid="sentinel-genesis-progress">
                  {rosterCount}/{participantCount}
                </span>
              </div>
              <Textarea
                variant="code"
                class="min-h-28 rounded-none bg-card py-3 text-foreground"
                readonly
                data-testid="sentinel-genesis-request-output"
                value={request}
              />
              <Button
                variant="terminal"
                class="inline-flex items-center gap-2 border-dim"
                data-testid="sentinel-genesis-copy-request"
                onclick={() =>
                  void (() => {
                    const copySentinelRequestArgs: ConstructorParameters<
                      typeof SentinelRequestClipboard
                    >[0] = {
                      request,
                      onCopied: () => {
                        copied = true;
                        setTimeout(() => (copied = false), 1500);
                      },
                      onFailure: () =>
                        (vault.errorMsg = vault.t(
                          I18N_KEYS.LoginSentinelGenesisCopyFailed,
                        )),
                    };
                    return new SentinelRequestClipboard(
                      copySentinelRequestArgs,
                    ).execute();
                  })()}
              >
                <Copy class="size-4" />
                {copied
                  ? vault.t(I18N_KEYS.CommonCopied)
                  : vault.t(I18N_KEYS.CommonCopy)}
              </Button>
              {#if status === SentinelGenesisPhase.CollectingParticipants}
                <Label variant="plain" class="block text-terminal">
                  ? {vault.t(I18N_KEYS.LoginSentinelGenesisResponseLabel)} ›
                  <Textarea
                    variant="code"
                    class="mt-2 min-h-24 rounded-none bg-card py-3 text-foreground outline-none focus:border-terminal"
                    data-testid="sentinel-genesis-response-input"
                    bind:value={response}
                    placeholder={vault.t(
                      I18N_KEYS.LoginSentinelGenesisResponsePlaceholder,
                    )}
                  />
                </Label>
                <Button
                  variant="terminal"
                  class="inline-flex items-center gap-2 border-dim bg-secondary px-5 py-3 text-foreground disabled:opacity-30"
                  data-testid="sentinel-genesis-add-participant"
                  disabled={!response.trim() || isBusy || actionBusy}
                  onclick={() => void addParticipant()}
                >
                  {#if actionBusy}<RefreshCw
                      class="size-4 animate-spin"
                    />{:else}<KeyRound class="size-4" />{/if}
                  {vault.t(I18N_KEYS.LoginSentinelGenesisAddParticipant)}
                </Button>
              {/if}
            </div>
          {/if}

          <div class="mt-7">
            {#if status === SentinelGenesisPhase.Inactive && policyStep === SentinelTerminalPolicyStep.Total}
              <p>
                <span class="text-terminal">?</span>
                {vault.t(I18N_KEYS.LoginSentinelTerminalTotalQuestion)}
              </p>
              <div class="mt-3 flex flex-wrap gap-2">
                {#each policyDraft.participantChoices as choice (choice)}
                  <Button
                    variant="terminal"
                    {...choice === participantCount
                      ? {
                          "data-testid": "sentinel-genesis-participant-count",
                        }
                      : {}}
                    class={choice === participantCount ? "border-terminal bg-secondary text-foreground" : "border-border text-muted-foreground"}
                    data-participant-count={choice}
                    onclick={() => chooseTotal(choice)}
                    >❯ {choice}
                    {vault.t(I18N_KEYS.LoginSentinelTerminalDevices)}</Button
                  >
                {/each}
              </div>
            {:else if status === SentinelGenesisPhase.Inactive && policyStep === SentinelTerminalPolicyStep.Threshold}
              <p>
                <span class="text-terminal">?</span>
                {vault.t(I18N_KEYS.LoginSentinelTerminalThresholdQuestion)}
              </p>
              <div class="mt-3 flex flex-wrap gap-2">
                {#each policyDraft.thresholdChoices as choice (choice)}
                  <Button
                    variant="terminal"
                    {...choice === threshold
                      ? { "data-testid": "sentinel-genesis-threshold" }
                      : {}}
                    class={choice === threshold ? "border-terminal bg-secondary text-foreground" : "border-border text-muted-foreground"}
                    onclick={() => chooseThreshold(choice)}
                    >❯ {choice} of {participantCount}</Button
                  >
                {/each}
              </div>
            {:else if status === SentinelGenesisPhase.Inactive}
              <div class="flex flex-wrap items-center justify-between gap-4">
                <p>
                  <span class="text-terminal">?</span>
                  {vault.t(I18N_KEYS.LoginSentinelTerminalStartQuestion)}
                </p>
                <Button
                  variant="terminal"
                  class="flex items-center gap-2 border-terminal bg-secondary px-5 py-3 text-foreground disabled:opacity-30"
                  data-testid="sentinel-genesis-start"
                  disabled={!policyValid || isBusy || actionBusy}
                  onclick={() => void start()}
                >
                  <KeyRound class="size-4" />
                  {vault.t(I18N_KEYS.LoginSentinelGenesisStart)}
                </Button>
              </div>
            {:else if canFinalize}
              <Button
                variant="terminal"
                class="flex items-center gap-2 border-terminal bg-secondary px-5 py-3 text-foreground disabled:opacity-30"
                data-testid="sentinel-genesis-finalize"
                disabled={!canFinalize || isBusy || actionBusy}
                onclick={() => void finalize()}
              >
                <KeyRound class="size-4" />
                {vault.t(
                  status === SentinelGenesisPhase.AwaitingCompletionCheck
                    ? I18N_KEYS.LoginSentinelGenesisPhaseAwaitingCompletionCheck
                    : I18N_KEYS.LoginSentinelGenesisFinalize,
                )}
              </Button>
            {/if}
          </div>

          {#if status === SentinelGenesisPhase.DeliveringShares || deliveries.length > 0}
            <div
              class="mt-7 border border-terminal bg-secondary p-5 text-terminal"
              data-testid="sentinel-genesis-deliveries"
            >
              <p class="flex items-center gap-2 font-bold">
                <Check class="size-4" />
                {vault.t(I18N_KEYS.LoginSentinelGenesisDeliveryTitle)}
              </p>
              <p class="mt-2 text-xs text-muted-foreground">
                {vault.t(I18N_KEYS.LoginSentinelGenesisDeliveryDescription)}
              </p>
              {#each memberDeliveries as delivery, index (delivery.deviceId)}
              {@const participantMessage: Parameters<typeof vault.t>[0] = { key: I18N_KEYS.LoginSentinelGenesisNumberedParticipant, replacements: { number: String(index + 2) } }}
                <div class="mt-4 grid gap-3 sm:grid-cols-[110px_1fr]">
                  <EnrollmentQrCode
                    enrollmentLink={delivery.payload}
                    fallbackLabel={vault.t(I18N_KEYS.LoginSentinelQrTooLong)}
                    loadingLabel={vault.t(
                      I18N_KEYS.LoginSentinelGenesisQrLoading,
                    )}
                    dense
                  />
                  <div>
                    <p class="text-xs">
                      {vault.t(participantMessage)}
                    </p>
                    <Textarea
                      variant="code"
                      class="mt-2 min-h-20 rounded-none bg-card py-3"
                      readonly
                      data-testid="sentinel-genesis-delivery-output"
                      value={delivery.payload}
                    />
                    <SentinelDeliveryCopy {vault} payload={delivery.payload} />
                  </div>
                </div>
              {/each}
              <p class="mt-5 font-bold">
                {vault.t(I18N_KEYS.LoginSentinelOnboardingVaultReadyTitle)}
              </p>
              <p class="mt-2 text-xs text-muted-foreground">
                {vault.t(
                  I18N_KEYS.LoginSentinelOnboardingVaultReadyDescription,
                )}
              </p>
              <Button
                variant="terminal"
                class="mt-5 border-terminal px-5 py-3 disabled:opacity-30"
                data-testid="sentinel-genesis-delivery-complete"
                disabled={memberDeliveries.length === 0}
                onclick={async () => {
                  const completed = await onCompleteDelivery();
                  if (completed.isErr())
                    vault.errorMsg = vault.t(completed.error.translationKey);
                }}
              >
                {vault.t(I18N_KEYS.LoginSentinelOnboardingFinishAction)}
              </Button>
            </div>
          {/if}
        </div>
      </div>

      <aside class="flex flex-col bg-background p-5 text-xs">
        <p class="text-muted-foreground">SESSION STATE</p>
        <dl class="mt-5 space-y-4">
          <div>
            <dt class="text-muted-foreground">DRAFT</dt>
            <dd class="mt-1 break-words text-terminal">{name}</dd>
          </div>
          <div>
            <dt class="text-muted-foreground">POLICY</dt>
            <dd class="mt-1 text-terminal">
              {threshold}-OF-{participantCount}
            </dd>
          </div>
          <div>
            <dt class="text-muted-foreground">ROSTER</dt>
            <dd class="mt-1 text-terminal">
              {rosterCount}/{participantCount} VERIFIED
            </dd>
          </div>
          <div>
            <dt class="text-muted-foreground">VAULT</dt>
            <dd
              class={`mt-1 ${status === SentinelGenesisPhase.DeliveringShares || status === SentinelGenesisPhase.Complete ? "text-terminal" : "text-warning"}`}
            >
              {status === SentinelGenesisPhase.DeliveringShares ||
              status === SentinelGenesisPhase.Complete
                ? "SEALED"
                : "DOES NOT EXIST"}
            </dd>
          </div>
        </dl>
        <div class="mt-8 border-t border-border pt-5">
          <p class="text-muted-foreground">WORKFLOW</p>
          <ol class="mt-4 space-y-4">
            {#each ["Name draft", "Set N / K", vault.t(I18N_KEYS.LoginSentinelGenesisCollectTitle), "Seal vault"] as item, index (item)}
              <li
                class={`flex items-center gap-3 ${index + 1 < workflowStage ? "text-terminal" : index + 1 === workflowStage ? "text-warning" : "text-muted-foreground"}`}
              >
                <span
                  class="grid size-5 place-items-center border border-current"
                  >{index + 1 < workflowStage ? "✓" : index + 1}</span
                >
                {item}
              </li>
            {/each}
          </ol>
        </div>
        <p class="mt-auto pt-8 text-[9px] leading-4 text-muted-foreground">
          {vault.t(I18N_KEYS.LoginSentinelTerminalFooter)}
        </p>
      </aside>
    </div>
  </section>
</div>
