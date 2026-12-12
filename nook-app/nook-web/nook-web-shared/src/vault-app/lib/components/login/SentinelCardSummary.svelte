<script lang="ts">
  import { Check, ShieldCheck } from "@lucide/svelte";
  import {
    SentinelGenesisPhase,
    sentinel_genesis_phase_translation_key,
    sentinel_terminal_phase_label,
  } from "$app-wasm";
  import { I18N_KEYS, type I18nKey } from "../../../../generated/i18n-keys";
  import { Textarea } from "$lib/components/ui/textarea";
  import EnrollmentQrCode from "$lib/components/EnrollmentQrCode.svelte";
  import SentinelCopyButton from "./SentinelCopyButton.svelte";
  import SentinelMemberDeliveries from "./SentinelMemberDeliveries.svelte";
  import { SentinelDashboard, SentinelCardOnboardingStage } from "./sentinel-dashboard-state";
  import type { SentinelDashboardView } from "./sentinel-dashboard-surface-contract";

  let {
    vault,
    name,
    participantCount,
    status,
    request,
    memberDeliveries,
    showDeliveries,
    onboardingStage,
    rosterCount,
    policyLabel,
  }: Pick<SentinelDashboardView,
    "vault" | "name" | "participantCount" | "status" | "request" |
    "memberDeliveries" | "showDeliveries"
  > & {
    onboardingStage: SentinelCardOnboardingStage;
    rosterCount: number;
    policyLabel: (key: I18nKey) => string;
  } = $props();

  const t: typeof vault.t = (request) => vault.t(request);
</script>

<div data-testid="sentinel-onboarding-summary-column">
  <p
    class="font-mono text-[10px] tracking-[0.18em] text-muted-foreground uppercase"
  >
    {t(I18N_KEYS.LoginSentinelCardStackActiveConfiguration)}
  </p>
  <div
    class="relative mt-5 overflow-hidden border border-border border-l-4 border-l-primary bg-card p-5 shadow-[0_35px_80px_var(--pocket-shade)] [background-image:linear-gradient(color-mix(in_srgb,var(--primary)_2.5%,transparent)_1px,transparent_1px),linear-gradient(90deg,color-mix(in_srgb,var(--primary)_2.5%,transparent)_1px,transparent_1px)] [background-size:32px_32px] sm:p-6"
    data-testid="sentinel-onboarding-vault-summary"
    data-layout="compact"
  >
    <div class="relative flex items-start justify-between gap-4">
      <div class="flex items-center gap-3">
        <ShieldCheck class="text-primary" />
        <span class="text-sm font-semibold tracking-wider">
          {t(I18N_KEYS.LoginSentinelCardStackControlPlane)}
        </span>
      </div>
      <span
        class="border border-border bg-background px-3 py-2 font-mono text-[9px] tracking-wider text-muted-foreground"
      >
        {#if status === SentinelGenesisPhase.Inactive}
          {t(I18N_KEYS.LoginSentinelCardStackPreGenesis)}
        {:else}
          {sentinel_terminal_phase_label(t(sentinel_genesis_phase_translation_key(status)))}
        {/if}
      </span>
    </div>

    <dl
      class="relative mt-5 grid gap-3 sm:grid-cols-[minmax(0,1.35fr)_minmax(0,1fr)_auto]"
      data-testid="sentinel-onboarding-summary-details"
    >
      <div class="min-w-0 border border-foreground/10 bg-background/60 px-3 py-2">
        <dt
          class="font-mono text-[9px] tracking-[0.14em] text-muted-foreground uppercase"
        >
          {t(I18N_KEYS.LoginSentinelCardStackModuleIdentity)}
        </dt>
        <dd
          class="mt-1 truncate text-sm leading-tight font-semibold text-foreground"
          data-testid="sentinel-onboarding-summary-name"
        >
          {name.trim() || t(I18N_KEYS.LoginSentinelOnboardingNotSet)}
        </dd>
      </div>
      <div class="min-w-0 border border-foreground/10 bg-background/60 px-3 py-2">
        <dt
          class="font-mono text-[9px] tracking-[0.14em] text-muted-foreground uppercase"
        >
          {t(I18N_KEYS.LoginSentinelCardStackPolicy)}
        </dt>
        <dd
          class="mt-1 font-mono text-sm leading-tight text-foreground"
          data-testid="sentinel-onboarding-summary-policy"
        >
          {#if onboardingStage === SentinelCardOnboardingStage.Identity || onboardingStage === SentinelCardOnboardingStage.Name}
            {t(I18N_KEYS.LoginSentinelOnboardingNotSet)}
          {:else}
            {policyLabel(I18N_KEYS.LoginSentinelOnboardingThresholdSummary)}
          {/if}
        </dd>
      </div>
      <div
        class="border border-foreground/10 bg-background/60 px-3 py-2 sm:min-w-28"
      >
        <dt
          class="font-mono text-[9px] tracking-[0.14em] text-muted-foreground uppercase"
        >
          {t(I18N_KEYS.LoginSentinelOnboardingDevicesReady)}
        </dt>
        <dd
          class="mt-1 font-mono text-sm leading-tight text-foreground"
          data-testid="sentinel-onboarding-summary-devices"
        >
          {rosterCount} / {participantCount}
        </dd>
      </div>
    </dl>

    {#if status === SentinelGenesisPhase.CollectingParticipants || status === SentinelGenesisPhase.ReadyToFinalize}
      <div
        class="relative mt-6 space-y-4"
        data-testid="sentinel-genesis-ceremony-step"
      >
        <div>
          <h2 class="text-xl font-semibold">
            {t(I18N_KEYS.LoginSentinelGenesisCollectTitle)}
          </h2>
          <p class="mt-2 text-sm leading-6 text-muted-foreground">
            {t(I18N_KEYS.LoginSentinelGenesisCollectDescription)}
          </p>
        </div>
        <div
          class="border border-foreground/10 bg-background/60 p-4"
          data-testid="sentinel-genesis-request"
        >
          <div class="flex items-start justify-between gap-4">
            <div>
              <p class="text-sm font-semibold">
                {t(I18N_KEYS.LoginSentinelGenesisRequestTitle)}
              </p>
              <p class="mt-1 text-xs text-muted-foreground">
                {t(I18N_KEYS.LoginSentinelGenesisRequestDescription)}
              </p>
            </div>
            <span
              class="font-mono text-xs text-muted-foreground"
              data-testid="sentinel-genesis-progress"
            >
              {rosterCount} / {participantCount}
            </span>
          </div>
          {#if request}
            <div class="mt-4 grid gap-4 sm:grid-cols-[150px_1fr]">
              <EnrollmentQrCode
                enrollmentLink={request}
                fallbackLabel={t(I18N_KEYS.LoginSentinelQrTooLong)}
                loadingLabel={t(I18N_KEYS.LoginSentinelGenesisQrLoading)}
              />
              <div class="space-y-3">
                <Textarea
                  variant="code"
                  class="min-h-28 rounded-none border-foreground/15 py-3 text-foreground"
                  readonly
                  data-testid="sentinel-genesis-request-output"
                  value={request}
                />
                <SentinelCopyButton
                  {vault}
                  payload={request}
                  variant="outline"
                  class="border-foreground/20 bg-transparent text-foreground hover:bg-foreground/10 hover:text-foreground"
                  testId="sentinel-genesis-copy-request"
                />
              </div>
            </div>
          {/if}
        </div>
        <p
          class="border border-foreground/10 bg-background/60 p-3 text-xs leading-5 text-muted-foreground"
        >
          {t(I18N_KEYS.LoginSentinelGenesisAtomicNotice)}
        </p>
      </div>
    {/if}
  </div>

  {#if onboardingStage !== SentinelCardOnboardingStage.Identity || status !== SentinelGenesisPhase.Inactive}
    <div class="mt-6 flex items-center gap-3 text-xs text-muted-foreground">
      <span
        class="grid size-6 place-items-center rounded border border-foreground/20 bg-foreground/5"
        ><Check class="size-3" /></span
      >
      <span>
        {t(I18N_KEYS.LoginSentinelCardStackSharesReturn)}
      </span>
    </div>
  {/if}

  {#if showDeliveries}
    <div class="mt-8 space-y-4" data-testid="sentinel-genesis-deliveries">
      <h2 class="text-lg font-semibold">
        {t(I18N_KEYS.LoginSentinelGenesisDeliveryTitle)}
      </h2>
      <p class="text-sm text-muted-foreground">
        {t(I18N_KEYS.LoginSentinelGenesisDeliveryDescription)}
      </p>
      <SentinelMemberDeliveries
        {vault}
        {memberDeliveries}
        dashboard={SentinelDashboard.CardStack}
      />
    </div>
  {/if}
</div>
