<script lang="ts">
  import { Button } from "$lib/components/ui/button";
  import { Input } from "$lib/components/ui/input";
  import { Label } from "$lib/components/ui/label";
  import { Textarea } from "$lib/components/ui/textarea";
  import type { SentinelDashboardView } from "./sentinel-dashboard-surface-contract";
  import { I18N_KEYS } from "../../../../generated/i18n-keys";
  import {
    Check,
    KeyRound,
    RefreshCw,
    Terminal,
  } from "@lucide/svelte";
  import { MobileViewport } from "../mobile-shell/mobile-shell.svelte";
  import SetupDockBack from "./SetupDockBack.svelte";
  import BackButton from "$lib/components/workspace/BackButton.svelte";
  import SentinelCopyButton from "./SentinelCopyButton.svelte";
  import SentinelMemberDeliveries from "./SentinelMemberDeliveries.svelte";
  import SentinelTerminalPolicy from "./SentinelTerminalPolicy.svelte";
  import {
    SentinelDashboard,
    SentinelTerminalLineTone,
    SentinelTerminalPolicyStep,
  } from "$lib/components/login/sentinel-dashboard-state";
  import {
    SentinelGenesisPhase,
    sentinel_genesis_phase_translation_key,
    sentinel_terminal_phase_label,
  } from "$app-wasm";

  const viewport = new MobileViewport();
  type Line = { text: string; tone: SentinelTerminalLineTone };

  let {
    vault,
    name = $bindable(""),
    participantCount = $bindable(3),
    threshold = $bindable(2),
    status,
    request,
    participants,
    memberDeliveries,
    showDeliveries,
    actionBusy,
    canFinalize,
    policyDraft,
    policyValid,
    isBusy,
    onBack,
    onStart,
    onAddParticipant,
    onFinalize,
    onCompleteDelivery,
  }: SentinelDashboardView = $props();

  let policyStep = $state<SentinelTerminalPolicyStep>(
    SentinelTerminalPolicyStep.Total,
  );
  let response = $state("");

  const rosterCount = $derived(Math.max(1, participants.length));
  const workflowStage = $derived.by(() => {
    switch (status) {
      case SentinelGenesisPhase.DeliveringShares:
      case SentinelGenesisPhase.Complete:
        return 5;
      case SentinelGenesisPhase.ReadyToFinalize:
      case SentinelGenesisPhase.AwaitingCompletionCheck:
        return 4;
      case SentinelGenesisPhase.CollectingParticipants:
        return 3;
      case SentinelGenesisPhase.Inactive:
        switch (policyStep) {
          case SentinelTerminalPolicyStep.Total:
          case SentinelTerminalPolicyStep.Threshold:
            return 2;
          case SentinelTerminalPolicyStep.Confirm:
            return 3;
        }
    }
  });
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

  function scrollOutput(node: HTMLDivElement) {
    switch (policyStep) {
      case SentinelTerminalPolicyStep.Total:
        return;
      case SentinelTerminalPolicyStep.Threshold:
      case SentinelTerminalPolicyStep.Confirm:
        node.scrollTop = node.scrollHeight;
    }
  }

  function chooseTotal(value: number) {
    participantCount = value;
    const choices = policyDraft.thresholdChoices;
    if (!choices.includes(threshold)) {
      const lastChoice = choices[choices.length - 1];
      if (lastChoice) threshold = lastChoice;
    }
    policyStep = SentinelTerminalPolicyStep.Threshold;
  }

  function chooseThreshold(value: number) {
    threshold = value;
    policyStep = SentinelTerminalPolicyStep.Confirm;
  }

  async function addParticipant() {
    const payload = response.trim();
    if (!payload || isBusy || actionBusy) return;
    const request: Parameters<typeof onAddParticipant>[0] = { payload };
    const added = await onAddParticipant(request);
    if (added.isErr()) {
      vault.errorMsg = vault.t(added.error.translationKey);
      return;
    }
    if (response.trim() === payload) response = "";
  }
</script>

<div
  class="min-h-screen bg-background p-4 font-mono text-terminal md:p-10 md:pt-24"
  data-testid="sentinel-terminal-dashboard"
  data-sentinel-dashboard-focus
  tabindex="-1"
>
  {#if status === SentinelGenesisPhase.Inactive}
    {#if viewport.compact}
      <div class="mb-4">
        <SetupDockBack
          label={vault.t(I18N_KEYS.LoginSentinelDashboardChange)}
          testId="sentinel-dashboard-back"
          {onBack}
        />
      </div>
    {:else}
      <div class="fixed top-5 left-10 z-50">
        <BackButton
          label={vault.t(I18N_KEYS.LoginSentinelDashboardChange)}
          testId="sentinel-dashboard-back"
          {onBack}
        />
      </div>
    {/if}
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
          {@attach scrollOutput}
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

          {#if status === SentinelGenesisPhase.Inactive}
            <Label variant="caption" class="mt-5 block text-terminal">
              {vault.t(I18N_KEYS.LoginVaultNameLabel)}
              <Input
                class="mt-2 max-w-sm font-mono text-foreground focus:border-terminal"
                data-testid="sentinel-genesis-name-input"
                placeholder={vault.t(I18N_KEYS.LoginVaultNamePlaceholder)}
                disabled={isBusy || actionBusy}
                bind:value={name}
              />
            </Label>
          {/if}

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
              <SentinelCopyButton
                {vault}
                payload={request}
                variant="terminal"
                class="inline-flex items-center gap-2 border-dim"
                testId="sentinel-genesis-copy-request"
              />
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
            {#if status === SentinelGenesisPhase.Inactive}
              <SentinelTerminalPolicy
                {vault}
                {policyStep}
                {policyDraft}
                {participantCount}
                {threshold}
                disabled={!policyValid || isBusy || actionBusy}
                {chooseTotal}
                {chooseThreshold}
                {onStart}
              />
            {:else if canFinalize}
              <Button
                variant="terminal"
                class="flex items-center gap-2 border-terminal bg-secondary px-5 py-3 text-foreground disabled:opacity-30"
                data-testid="sentinel-genesis-finalize"
                disabled={!canFinalize || isBusy || actionBusy}
                onclick={() => void onFinalize()}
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

          {#if showDeliveries}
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
              <SentinelMemberDeliveries
                {vault}
                {memberDeliveries}
                dashboard={SentinelDashboard.Terminal}
              />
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
                onclick={() => void onCompleteDelivery()}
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
