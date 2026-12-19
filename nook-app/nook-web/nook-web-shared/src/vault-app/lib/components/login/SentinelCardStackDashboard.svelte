<script lang="ts">
  import { Checkbox } from "$lib/components/ui/checkbox";
  import { Input } from "$lib/components/ui/input";
  import { Label } from "$lib/components/ui/label";
  import { Textarea } from "$lib/components/ui/textarea";
  import { I18N_KEYS, type I18nKey } from "../../../../generated/i18n-keys";
  import {
    Check,
    Cpu,
    Plus,
    RefreshCw,
  } from "@lucide/svelte";
  import SetupDockBack from "$lib/components/login/SetupDockBack.svelte";
  import SentinelCardSummary from "./SentinelCardSummary.svelte";
  import { SentinelCardOnboardingStage } from "$lib/components/login/sentinel-dashboard-state";
  import { Button } from "$lib/components/ui/button";
  import * as Select from "$lib/components/ui/select";
  import type { VaultState } from "$lib/vault.svelte";
  import type { SentinelCardStackProperties } from "$lib/components/login/sentinel-card-stack-contract";
  import { SentinelGenesisPhase } from "$app-wasm";

  let {
    vault,
    name = $bindable(""),
    participantCount = $bindable(3),
    threshold = $bindable(2),
    status,
    request,
    participantResponse,
    participants,
    memberDeliveries,
    showDeliveries,
    actionBusy,
    canFinalize,
    policyDraft,
    policyValid,
    isBusy,
    initiatorFingerprint,
    initiatorKeyLoading,
    onPrepareInitiator,
    onBack,
    onStart,
    onAddParticipant,
    onFinalize,
    onCompleteDelivery,
  }: SentinelCardStackProperties = $props();

  let response = $state("");
  let loadedParticipantResponse = $state("");
  let participantLabel = $state("");
  let selected = $state(0);
  let deliveriesAcknowledged = $state(false);
  const t: VaultState["t"] = (request) => vault.t(request);

  const currentParticipant = $derived<Parameters<typeof t>[0]>({
    key: I18N_KEYS.LoginSentinelCardStackNamedParticipant,
    replacements: { name: t(I18N_KEYS.LoginSentinelCardStackThisDevice), number: "01" },
  });

  function participantStyle(index: number) {
    return [
      selected === index && "border-primary bg-accent shadow-[0_0_30px_color-mix(in_srgb,var(--primary)_8%,transparent)]",
      selected !== index && "border-foreground/5 border-l-border bg-secondary/85",
    ];
  }

  function rosterLabel(key: I18nKey) {
    const request: Parameters<typeof t>[0] = {
      key,
      replacements: { count: String(availableRosterSlots) },
    };
    return t(request);
  }

  function policyLabel(key: I18nKey) {
    const request: Parameters<typeof t>[0] = {
      key,
      replacements: {
        count: String(participantCount),
        threshold: String(threshold),
      },
    };
    return t(request);
  }

  const initiatorKey = $derived(participants[0]?.fingerprint || initiatorFingerprint);
  const initiatorKeyReady = $derived(Boolean(initiatorKey));
  const rosterCount = $derived(
    initiatorKeyReady ? Math.max(1, participants.length) : 0,
  );
  const availableRosterSlots = $derived(
    Math.max(0, participantCount - rosterCount),
  );
  // Only Name and Policy are user navigation. A phase or key readiness
  // change resets that choice to the step indicated by the ceremony.
  let onboardingStage = $derived.by((): SentinelCardOnboardingStage => {
    switch (status) {
      case SentinelGenesisPhase.Inactive:
        switch (initiatorKey) {
          case "":
            return SentinelCardOnboardingStage.Keyring;
          default:
            return SentinelCardOnboardingStage.Name;
        }
      case SentinelGenesisPhase.CollectingParticipants:
        return SentinelCardOnboardingStage.Roster;
      case SentinelGenesisPhase.ReadyToFinalize:
      case SentinelGenesisPhase.AwaitingCompletionCheck:
      case SentinelGenesisPhase.DeliveringShares:
      case SentinelGenesisPhase.Complete:
        return SentinelCardOnboardingStage.Build;
    }
  });
  const onboardingStep = $derived.by(() => {
    switch (onboardingStage) {
      case SentinelCardOnboardingStage.Keyring:
        return 0;
      case SentinelCardOnboardingStage.Name:
      case SentinelCardOnboardingStage.Policy:
        return 1;
      case SentinelCardOnboardingStage.Roster:
        return 2;
      case SentinelCardOnboardingStage.Build:
        return 3;
    }
  });

  $effect(() => {
    const incomingResponse = participantResponse.trim();
    if (
      incomingResponse &&
      incomingResponse !== loadedParticipantResponse &&
      status === SentinelGenesisPhase.CollectingParticipants
    ) {
      if (response.trim() && response.trim() !== incomingResponse)
        participantLabel = "";
      response = incomingResponse;
      loadedParticipantResponse = incomingResponse;
    }
  });

  function changeParticipantCount(value: string) {
    if (!value) return;
    participantCount = Number(value);
  }

  function changeThreshold(value: string) {
    if (!value) return;
    threshold = Number(value);
  }

  function continueToPolicy() {
    if (!initiatorKeyReady || !name.trim() || isBusy || actionBusy) return;
    onboardingStage = SentinelCardOnboardingStage.Policy;
  }

  async function addParticipant() {
    const payload = response.trim();
    if (
      !payload ||
      status !== SentinelGenesisPhase.CollectingParticipants ||
      availableRosterSlots === 0 ||
      isBusy ||
      actionBusy
    )
      return;
    const request: Parameters<typeof onAddParticipant>[0] = {
      payload,
      participantLabel: participantLabel.trim(),
    };
    const added = await onAddParticipant(request);
    if (added.isErr()) {
      vault.errorMsg = vault.t(added.error.translationKey);
      return;
    }
    // A second response link can arrive while the first admission is saving.
    if (response.trim() === payload) {
      response = "";
      if (participantLabel.trim() === request.participantLabel)
        participantLabel = "";
    }
    selected = participants.length;
  }
</script>

<div
  class="relative min-h-screen overflow-hidden bg-background text-foreground [background-image:var(--stack-light)]"
  data-testid="sentinel-card-stack-dashboard"
  data-sentinel-dashboard-focus
  tabindex="-1"
>
  <div
    class="pointer-events-none absolute inset-0 md:fixed opacity-45 [background-image:radial-gradient(var(--dim)_1px,transparent_1px)] [background-size:22px_22px]"
  ></div>

  <section class="relative mx-auto max-w-7xl px-6 pt-8 pb-12 sm:px-10 sm:pt-10">
    <header
      class="flex flex-col items-start gap-4 sm:flex-row sm:items-center sm:justify-between"
      data-testid="sentinel-dashboard-heading"
    >
      <div data-testid="sentinel-dashboard-brand">
        <p
          class="font-mono text-[10px] tracking-[0.24em] text-muted-foreground uppercase"
        >
          {t(I18N_KEYS.LoginSentinelCardStackEyebrow)}
        </p>
        <h1 class="mt-1 text-3xl font-semibold tracking-[0.18em]">SENTINEL</h1>
      </div>

      {#if status === SentinelGenesisPhase.Inactive}
        <SetupDockBack
          label={t(I18N_KEYS.LoginSentinelDashboardChange)}
          testId="sentinel-dashboard-back"
          {onBack}
        />
      {/if}
    </header>

    <ol
      class="mt-5 mb-8 grid gap-2 rounded-xl border border-foreground/10 bg-background/75 p-2 backdrop-blur-sm sm:grid-cols-4"
      data-testid="sentinel-onboarding-progress"
    >
      {#each [t(I18N_KEYS.LoginSentinelOnboardingStepKeys), t(I18N_KEYS.LoginSentinelOnboardingStepShares), t(I18N_KEYS.LoginSentinelOnboardingStepDevices), t(I18N_KEYS.LoginSentinelOnboardingStepBuild)] as label, index (label)}
        <li
          class={[
            "flex items-center gap-3 rounded-lg px-3 py-3 transition-colors",
            index === onboardingStep
              ? "bg-primary/10 text-foreground"
              : index < onboardingStep
                ? "text-success"
                : "text-muted-foreground",
          ]}
          data-current={index === onboardingStep ? "step" : false}
        >
          <span
            class={[
              "grid size-7 shrink-0 place-items-center rounded-full border font-mono text-[10px]",
              index < onboardingStep
                ? "border-success bg-success/10"
                : index === onboardingStep
                  ? "border-primary bg-primary/10 text-primary"
                  : "border-foreground/15",
            ]}
          >
            {#if index < onboardingStep}<Check
                class="size-3.5"
              />{:else}{String(index + 1).padStart(2, "0")}{/if}
          </span>
          <span class="text-[10px] font-semibold tracking-[0.12em] uppercase">
            {label}
          </span>
        </li>
      {/each}
    </ol>

    <div class="grid gap-10 lg:grid-cols-[minmax(0,0.85fr)_minmax(0,1.15fr)]">
      <div data-testid="sentinel-onboarding-actions-column">
        <p
          class="font-mono text-[10px] tracking-[0.18em] text-muted-foreground uppercase"
        >
          {t(I18N_KEYS.LoginSentinelCardStackParticipantCards)}
        </p>
        {#if onboardingStage === SentinelCardOnboardingStage.Keyring}
          <div
            class="mt-5 border border-primary/35 bg-primary/5 p-5 shadow-[0_0_40px_color-mix(in_srgb,var(--primary)_8%,transparent)]"
            data-testid="sentinel-onboarding-keyring"
          >
            <p class="font-mono text-[9px] tracking-[0.18em] text-primary">
              {t(I18N_KEYS.LoginSentinelOnboardingFirstStep)}
            </p>
            <h2 class="mt-3 text-xl font-semibold">
              {t(I18N_KEYS.LoginSentinelOnboardingCreateKeysTitle)}
            </h2>
            <p class="mt-2 text-sm leading-6 text-muted-foreground">
              {t(I18N_KEYS.LoginSentinelOnboardingCreateKeysDescription)}
            </p>
          </div>
        {/if}
        <div class="mt-5 space-y-3">
          <Button
            variant="card-row"
            class={participantStyle(0)}
            data-testid="sentinel-onboarding-create-keys"
            onclick={() => {
              selected = 0;
              if (!initiatorKeyReady) void onPrepareInitiator();
            }}
          >
            <span
              class="grid size-10 place-items-center border border-dim bg-background text-primary"
            >
              <Cpu class="size-5" />
            </span>
            <span class="min-w-0">
              <b class="block truncate text-sm">
                {t(currentParticipant)}
              </b>
              <span
                class="mt-1 block truncate font-mono text-[10px] text-muted-foreground"
              >
                {initiatorKey ||
                  t(I18N_KEYS.LoginSentinelCardStackKeyPending)}
                ·
                {initiatorKeyReady
                  ? t(I18N_KEYS.LoginSentinelCardStackAutomaticallyIncluded)
                  : t(I18N_KEYS.LoginSentinelCardStackInitializeDevice)}
              </span>
            </span>
            {#if initiatorKeyLoading}
              <RefreshCw class="size-4 animate-spin text-primary" />
            {:else if initiatorKeyReady}
              <Check class="size-4 text-success" />
            {:else}
              <span
                class="rounded-full border border-primary/40 bg-primary/10 px-3 py-2 font-mono text-[9px] tracking-wider text-primary shadow-[0_0_24px_color-mix(in_srgb,var(--primary)_12%,transparent)]"
              >
                {t(I18N_KEYS.LoginSentinelOnboardingCreateKeysAction)}
              </span>
            {/if}
          </Button>

          {#if initiatorKeyReady && onboardingStage !== SentinelCardOnboardingStage.Keyring && onboardingStage !== SentinelCardOnboardingStage.Name}
            <Button
              variant="card-row"
              class="border-foreground/10 border-l-success bg-secondary/85 py-4 hover:border-primary/60 hover:bg-accent disabled:cursor-default disabled:hover:border-foreground/10 disabled:hover:border-l-success disabled:hover:bg-secondary/85"
              data-testid="sentinel-onboarding-name-summary-card"
              aria-label={t(I18N_KEYS.LoginVaultNameLabel)}
              disabled={status !== SentinelGenesisPhase.Inactive ||
                isBusy ||
                actionBusy}
              onclick={() =>
                (onboardingStage = SentinelCardOnboardingStage.Name)}
            >
              <span
                class="grid size-10 place-items-center border border-dim bg-background font-mono text-[10px] text-primary"
              >
                02
              </span>
              <span class="min-w-0">
                <span
                  class="block font-mono text-[9px] tracking-[0.16em] text-muted-foreground uppercase"
                >
                  {t(I18N_KEYS.LoginVaultNameLabel)}
                </span>
                <b class="mt-1 block truncate text-sm text-foreground">{name}</b>
              </span>
              <Check class="size-4 text-success" />
            </Button>
          {/if}

          {#each participants.slice(1) as participant, index (participant.deviceId)}
            {@const participantMessage: Parameters<typeof t>[0] = { key: I18N_KEYS.LoginSentinelCardStackNamedParticipant, replacements: { name: participant.label || participant.deviceId, number: String(index + 2).padStart(2, "0") } }}
            <Button
              variant="card-row"
              class={participantStyle(index + 1)}
              onclick={() => (selected = index + 1)}
            >
              <span
                class="grid size-10 place-items-center border border-dim bg-background font-mono text-[9px] text-muted-foreground"
              >
                P-{String(index + 2).padStart(2, "0")}
              </span>
              <span class="min-w-0">
                <b class="block truncate text-sm">
                  {t(participantMessage)}
                </b>
                <span
                  class="mt-1 block truncate font-mono text-[10px] text-muted-foreground"
                >
                  {participant.fingerprint}
                </span>
              </span>
              <Check class="size-4 text-success" />
            </Button>
          {/each}

          {#if status === SentinelGenesisPhase.CollectingParticipants && availableRosterSlots > 0}
            <div class="border border-dashed border-border p-4">
              <div class="flex items-center justify-between gap-4">
                <div>
                  <p class="text-sm text-foreground">
                    {t(I18N_KEYS.LoginSentinelCardStackAddParticipant)}
                  </p>
                  <p class="mt-1 font-mono text-[9px] text-muted-foreground">
                    {rosterLabel(
                      I18N_KEYS.LoginSentinelCardStackSlotsRemaining,
                    )}
                  </p>
                </div>
                <Button
                  variant="plain"
                  class="grid size-10 shrink-0 place-items-center rounded-full bg-primary text-primary-foreground disabled:opacity-30"
                  data-testid="sentinel-genesis-add-participant"
                  aria-label={t(I18N_KEYS.LoginSentinelGenesisAddParticipant)}
                  disabled={!participantLabel.trim() ||
                    !response.trim() ||
                    isBusy ||
                    actionBusy}
                  onclick={() => void addParticipant()}
                >
                  {#if actionBusy}<RefreshCw
                      class="size-5 animate-spin"
                    />{:else}<Plus class="size-5" />{/if}
                </Button>
              </div>
              <div
                class="mt-4 grid gap-4"
                data-testid="sentinel-genesis-participant-fields"
              >
                <Label
                  variant="plain"
                  class="text-[9px] tracking-wider text-muted-foreground uppercase"
                >
                  {t(I18N_KEYS.LoginSentinelCardStackDeviceNameLabel)}
                  <Input
                    variant="plain"
                    class="mt-2 h-11 w-full border border-foreground/20 bg-background px-3 text-sm text-foreground outline-none placeholder:text-muted-foreground focus:border-primary"
                    data-testid="sentinel-genesis-participant-name"
                    maxlength={80}
                    placeholder={t(
                      I18N_KEYS.LoginSentinelCardStackDeviceNamePlaceholder,
                    )}
                    bind:value={participantLabel}
                  />
                </Label>
                <Label
                  variant="plain"
                  class="text-[9px] tracking-wider text-muted-foreground uppercase"
                >
                  {t(I18N_KEYS.LoginSentinelCardStackPublicKeyLabel)}
                  <Textarea
                    variant="code"
                    class="mt-2 min-h-24 resize-y rounded-none border-foreground/20 py-3 text-foreground outline-none placeholder:text-muted-foreground focus:border-primary"
                    data-testid="sentinel-genesis-response-input"
                    placeholder={t(
                      I18N_KEYS.LoginSentinelCardStackPublicKeyPlaceholder,
                    )}
                    bind:value={response}
                  />
                </Label>
                {#if response}
                  <div
                    class="border border-success/40 bg-success/5 px-3 py-3"
                    data-testid="sentinel-genesis-authentication-ready"
                    aria-live="polite"
                  >
                    <p
                      class="flex items-center gap-2 text-[10px] font-semibold tracking-wider text-success uppercase"
                    >
                      <Check class="size-4" />
                      {t(I18N_KEYS.LoginSentinelCardStackAuthenticationReady)}
                    </p>
                    <p class="mt-2 text-xs leading-5 text-muted-foreground">
                      {t(
                        I18N_KEYS.LoginSentinelCardStackAuthenticationReadyHelp,
                      )}
                    </p>
                  </div>
                {:else}
                  <div
                    class="border border-foreground/15 bg-foreground/[0.025] px-3 py-3"
                    data-testid="sentinel-genesis-authentication-instructions"
                  >
                    <p
                      class="text-[10px] font-semibold tracking-wider text-muted-foreground uppercase"
                    >
                      {t(I18N_KEYS.LoginSentinelCardStackAuthenticationLabel)}
                    </p>
                    <p class="mt-2 text-xs leading-5 text-muted-foreground">
                      {t(I18N_KEYS.LoginSentinelCardStackAuthenticationHelp)}
                    </p>
                  </div>
                {/if}
              </div>
            </div>
          {/if}

          {#if onboardingStage === SentinelCardOnboardingStage.Roster}
            <div
              class="flex flex-wrap items-center justify-between gap-3 border border-foreground/10 bg-foreground/[0.035] px-4 py-3"
              data-testid="sentinel-onboarding-roster-next"
            >
              <p class="text-xs font-semibold text-foreground">
                {t(I18N_KEYS.LoginSentinelOnboardingRosterTitle)}
              </p>
              <p
                class="font-mono text-[9px] tracking-wider text-muted-foreground uppercase"
                data-testid="sentinel-onboarding-devices-remaining"
              >
                {rosterLabel(I18N_KEYS.LoginSentinelOnboardingDevicesRemaining)}
              </p>
            </div>
          {/if}
        </div>

        {#if status === SentinelGenesisPhase.Inactive && onboardingStage === SentinelCardOnboardingStage.Name}
          <section
            class="mt-5 border border-primary bg-accent px-5 py-5 shadow-[0_0_30px_color-mix(in_srgb,var(--primary)_8%,transparent)]"
            data-testid="sentinel-genesis-name-step"
          >
            <div class="flex flex-wrap items-end gap-5">
              <Label variant="plain" class="min-w-56 flex-1">
                <span
                  class="block font-mono text-[9px] tracking-[0.16em] text-primary"
                >
                  {t(I18N_KEYS.LoginLandingStepName)}
                </span>
                <span
                  class="mt-3 block text-[10px] tracking-[0.14em] text-muted-foreground uppercase"
                >
                  {t(I18N_KEYS.LoginVaultNameLabel)}
                </span>
                <Input
                  variant="plain"
                  class="mt-1 w-full border-b border-foreground/35 bg-transparent py-2 text-xl font-medium text-foreground outline-none placeholder:text-muted-foreground focus:border-primary"
                  data-testid="sentinel-genesis-name-input"
                  placeholder={t(I18N_KEYS.LoginVaultNamePlaceholder)}
                  bind:value={name}
                />
              </Label>
              <Button
                variant="plain"
                disabled={!name.trim() || isBusy || actionBusy}
                class="rounded-[var(--button-radius)] border border-primary/45 bg-primary/10 px-5 py-3 font-mono text-[9px] tracking-wider text-primary uppercase transition hover:bg-primary/20 disabled:cursor-not-allowed disabled:opacity-30"
                data-testid="sentinel-onboarding-continue-policy"
                onclick={continueToPolicy}
              >
                {t(I18N_KEYS.LoginCreateWizardContinue)}
              </Button>
            </div>
          </section>
        {:else if status === SentinelGenesisPhase.Inactive && onboardingStage === SentinelCardOnboardingStage.Policy}
          <section
            class="mt-5 border border-primary bg-accent px-5 py-5 shadow-[0_0_30px_color-mix(in_srgb,var(--primary)_8%,transparent)]"
            data-testid="sentinel-genesis-policy-step"
          >
            <p class="font-mono text-[9px] tracking-[0.16em] text-primary">
              {t(I18N_KEYS.LoginSentinelOnboardingPolicyStep)}
            </p>
            <div class="mt-4" data-testid="sentinel-onboarding-policy">
              <div class="max-w-sm">
                <span
                  class="text-[10px] tracking-wider text-muted-foreground uppercase"
                >
                  {t(I18N_KEYS.LoginSentinelCardStackThresholdPolicy)}
                </span>
                <span
                  class="mt-2 grid h-16 grid-cols-[1fr_auto_1fr] items-center gap-4 border-b border-foreground/70"
                >
                  <Select.Root
                    type="single"
                    value={String(threshold)}
                    onValueChange={changeThreshold}
                  >
                    <Select.Trigger
                      class="h-auto w-full gap-3 rounded-none border-0 bg-transparent p-0 text-left text-foreground shadow-none focus-visible:ring-1 focus-visible:ring-primary [&_svg]:text-muted-foreground"
                      data-testid="sentinel-genesis-threshold"
                      data-value={threshold}
                      aria-label={t(I18N_KEYS.LoginSentinelGenesisThreshold)}
                    >
                      <span>
                        <span class="block text-3xl font-light text-foreground">
                          {threshold}
                        </span>
                        <small
                          class="mt-1 block text-[8px] tracking-wider text-muted-foreground uppercase"
                          >{t(I18N_KEYS.LoginSentinelCardStackNeeded)}</small
                        >
                      </span>
                    </Select.Trigger>
                    <Select.Content
                      portalProps={{ disabled: true }}
                      side="top"
                      class="max-h-80 border border-border bg-background p-1 text-foreground shadow-2xl ring-0"
                    >
                      {#each policyDraft.thresholdChoices as option (option)}
                        <Select.Item
                          value={String(option)}
                          class="rounded-none px-3 py-2 font-mono text-sm text-foreground data-highlighted:bg-accent data-highlighted:text-foreground"
                          data-testid={`sentinel-threshold-option-${option}`}
                        >
                          {option}
                        </Select.Item>
                      {/each}
                    </Select.Content>
                  </Select.Root>
                  <span class="text-2xl font-light text-foreground/35">/</span>
                  <Select.Root
                    type="single"
                    value={String(participantCount)}
                    onValueChange={changeParticipantCount}
                  >
                    <Select.Trigger
                      class="h-auto w-full gap-3 rounded-none border-0 bg-transparent p-0 text-left text-foreground shadow-none focus-visible:ring-1 focus-visible:ring-primary [&_svg]:text-muted-foreground"
                      data-testid="sentinel-genesis-participant-count"
                      data-value={participantCount}
                      aria-label={t(
                        I18N_KEYS.LoginSentinelGenesisParticipantCount,
                      )}
                    >
                      <span>
                        <span class="block text-3xl font-light text-foreground">
                          {participantCount}
                        </span>
                        <small
                          class="mt-1 block text-[8px] tracking-wider text-muted-foreground uppercase"
                          >{t(I18N_KEYS.LoginSentinelCardStackTotal)}</small
                        >
                      </span>
                    </Select.Trigger>
                    <Select.Content
                      portalProps={{ disabled: true }}
                      side="top"
                      class="max-h-80 border border-border bg-background p-1 text-foreground shadow-2xl ring-0"
                    >
                      {#each policyDraft.participantChoices.filter( (option) => [3, 4, 5].includes(option) ) as option (option)}
                        <Select.Item
                          value={String(option)}
                          class="rounded-none px-3 py-2 font-mono text-sm text-foreground data-highlighted:bg-accent data-highlighted:text-foreground"
                          data-testid={`sentinel-participant-count-option-${option}`}
                        >
                          {option}
                        </Select.Item>
                      {/each}
                    </Select.Content>
                  </Select.Root>
                </span>
              </div>
            </div>

            <div class="mt-5 flex flex-wrap items-center justify-between gap-3">
              <SetupDockBack
                label={t(I18N_KEYS.CommonBack)}
                testId="sentinel-onboarding-policy-back"
                onBack={() =>
                  (onboardingStage = SentinelCardOnboardingStage.Name)}
              />
              <Button
                variant="plain"
                disabled={!policyValid || isBusy || actionBusy}
                class="rounded-[var(--button-radius)] bg-primary px-5 py-3 text-[10px] font-bold tracking-wide text-primary-foreground uppercase shadow-[0_8px_24px_color-mix(in_srgb,var(--primary)_18%,transparent)] transition hover:bg-primary/90 disabled:cursor-not-allowed disabled:opacity-25"
                data-testid="sentinel-onboarding-continue-devices"
                onclick={() => void onStart()}
              >
                {policyLabel(
                  I18N_KEYS.LoginSentinelOnboardingContinueWithDevices,
                )}
              </Button>
            </div>
          </section>
        {:else if status === SentinelGenesisPhase.CollectingParticipants || canFinalize}
          <div class="mt-6 flex justify-end">
            <Button
              variant="plain"
              disabled={!canFinalize || isBusy || actionBusy}
              class="rounded-[var(--button-radius)] bg-primary px-7 py-4 text-xs font-bold tracking-wide text-primary-foreground uppercase shadow-[0_12px_30px_color-mix(in_srgb,var(--primary)_18%,transparent)] disabled:opacity-25"
              data-testid="sentinel-genesis-finalize"
              onclick={() => void onFinalize()}
            >
              {#if actionBusy}<RefreshCw
                  class="mr-2 inline size-4 animate-spin"
                />{/if}
              {t(
                status === SentinelGenesisPhase.AwaitingCompletionCheck
                  ? I18N_KEYS.LoginSentinelGenesisPhaseAwaitingCompletionCheck
                  : I18N_KEYS.LoginSentinelGenesisFinalize,
              )}
            </Button>
          </div>
        {/if}

        {#if showDeliveries}
          <div
            class="mt-8 rounded-lg border border-primary/25 bg-primary/5 p-6"
            data-testid="sentinel-onboarding-delivery-actions"
          >
            <p
              class="font-mono text-[10px] tracking-[0.16em] text-primary uppercase"
            >
              {t(I18N_KEYS.LoginSentinelOnboardingVaultReadyStep)}
            </p>
            <h2 class="mt-2 text-xl font-semibold">
              {t(I18N_KEYS.LoginSentinelOnboardingVaultReadyTitle)}
            </h2>
            <p class="mt-2 text-sm leading-relaxed text-muted-foreground">
              {t(I18N_KEYS.LoginSentinelOnboardingVaultReadyDescription)}
            </p>
            <Label
              variant="plain"
              class="mt-5 flex cursor-pointer items-start gap-3 border border-foreground/10 bg-background/60 p-3 text-xs leading-5 text-foreground"
            >
              <Checkbox
                class="mt-0.5 size-4 accent-primary"
                bind:checked={deliveriesAcknowledged}
                data-testid="sentinel-genesis-delivery-acknowledgement"
              />
              <span>
                {t(I18N_KEYS.LoginSentinelOnboardingDeliveryAcknowledgement)}
              </span>
            </Label>
            <Button
              type="button"
              class="mt-5"
              data-testid="sentinel-genesis-delivery-complete"
              disabled={memberDeliveries.length === 0 ||
                !deliveriesAcknowledged}
              onclick={() => void onCompleteDelivery()}
            >
              {t(I18N_KEYS.LoginSentinelOnboardingFinishAction)}
            </Button>
          </div>
        {/if}
      </div>

      <SentinelCardSummary
        {vault}
        {name}
        {participantCount}
        {status}
        {request}
        {memberDeliveries}
        {showDeliveries}
        {onboardingStage}
        {rosterCount}
        {policyLabel}
      />
    </div>

    <footer
      class="mt-14 border-t border-foreground/[0.08] pt-5 text-center font-mono text-[8px] tracking-[0.14em] text-muted-foreground uppercase"
    >
      {t(I18N_KEYS.LoginSentinelCardStackFooter)}
    </footer>
  </section>
</div>
