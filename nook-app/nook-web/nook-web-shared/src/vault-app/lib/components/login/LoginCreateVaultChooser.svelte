<script lang="ts">
  import { err } from "neverthrow";
  import {
    VaultStorageFailure,
    VaultStorageFailureKind,
  } from "$lib/runtime/storage-failure";
  import type {
    LoginCreateVaultChooserProps,
    SentinelGenesisParticipation,
  } from "./login-create-vault-chooser-contract";
  import type { SentinelParticipation } from "./sentinel-card-stack-contract";
  import type { SentinelDashboardSurfaceProps } from "./sentinel-dashboard-surface-contract";
  import type {
    SentinelActionResult,
    SentinelGenesisParticipantResponseOutcome,
  } from "$lib/vault/sentinel-genesis";

  import { I18N_KEYS } from "../../../../generated/i18n-keys";
  import { getContext, type ComponentProps } from "svelte";
  import type { Attachment } from "svelte/attachments";
  import { Dialog } from "bits-ui";
  import {
    ArrowRight,
    Check,
    Layers3,
    Terminal,
    Users,
  } from "@lucide/svelte";
  import PasskeyAuthOverlay from "$lib/components/PasskeyAuthOverlay.svelte";
  import { focusAfterRender } from "./focus-after-render";
  import BackButton from "$lib/components/workspace/BackButton.svelte";
  import LoginExistingKeyringPaths from "$lib/components/login/LoginExistingKeyringPaths.svelte";
  import FirstVaultStart from "$lib/components/login/FirstVaultStart.svelte";
  import SentinelUnlockParticipantHelper from "$lib/components/login/SentinelUnlockParticipantHelper.svelte";
  import SentinelGenesisJoinFlow from "$lib/components/login/SentinelGenesisJoinFlow.svelte";
  import SentinelDashboardSurface from "$lib/components/login/SentinelDashboardSurface.svelte";
  import {
    SentinelDashboard,
    SentinelDashboardChoiceKind,
    type SentinelDashboardChoice,
  } from "$lib/components/login/sentinel-dashboard-state";
  import {
    ChosenVaultPath,
    VaultCreationWizardStep,
  } from "./login-create-vault-chooser-state";
  import { VaultType } from "$lib/vault/architecture-model";
  import { sentinelGenesisBrowser } from "$lib/enrollment/sentinel-genesis-link";
  import {
    SentinelGenesisPhase,
    evaluate_sentinel_policy_draft,
    VaultApplication,
    sentinel_genesis_participant_fingerprint,
  } from "$app-wasm";

  let {
    utilities,
    vault,
    appKind,
    isVerifying,
    isInitializing,
    returning = $bindable(false),
    onCreateDeviceVault,
    onConnectStorage,
    onUseEnrollmentCode,
    onStartSentinelGenesis,
    onAddSentinelGenesisParticipantResponse,
    onFinalizeSentinelGenesis,
    onCreateSentinelGenesisParticipantResponse,
    onCreateSentinelGenesisPublicKeyAnnouncement,
    onRememberSentinelGenesisRequest,
    onReceiveSentinelGenesisShare,
    onCompleteSentinelGenesisDelivery,
    sentinelGenesisPhase = SentinelGenesisPhase.Inactive,
    sentinelGenesisRequest = "",
    sentinelGenesisParticipants = [],
    sentinelGenesisDeliveries = [],
    sentinelInvitationRequest = "",
    sentinelParticipantResponsePending = false,
    sentinelParticipantResponse = "",
    sentinelOnboardingPackage = "",
    onAcceptSentinelOnboardingPackage,
    onFinishSentinelInvitation,
  }: LoginCreateVaultChooserProps = $props();

  type JoinFlowOptionalProps = Partial<
    Pick<
      ComponentProps<typeof SentinelGenesisJoinFlow>,
      | "onCreateParticipantResponse"
      | "onRememberRequest"
      | "onReceiveShare"
      | "onAcceptOnboardingPackage"
    >
  >;
  const joinFlowOptionalProps = $derived.by(() => {
    const props: JoinFlowOptionalProps = {};
    if (onCreateSentinelGenesisParticipantResponse)
      props.onCreateParticipantResponse =
        onCreateSentinelGenesisParticipantResponse;
    if (onRememberSentinelGenesisRequest)
      props.onRememberRequest = onRememberSentinelGenesisRequest;
    if (onReceiveSentinelGenesisShare)
      props.onReceiveShare = onReceiveSentinelGenesisShare;
    if (onAcceptSentinelOnboardingPackage)
      props.onAcceptOnboardingPackage = onAcceptSentinelOnboardingPackage;
    return props;
  });

  type DashboardOptionalProps = Partial<
    Pick<
      SentinelDashboardSurfaceProps,
      "onFinalizeSentinelGenesis" | "onCompleteSentinelGenesisDelivery"
    >
  >;
  const dashboardOptionalProps = $derived.by(() => {
    const props: DashboardOptionalProps = {};
    if (onFinalizeSentinelGenesis)
      props.onFinalizeSentinelGenesis = onFinalizeSentinelGenesis;
    if (onCompleteSentinelGenesisDelivery)
      props.onCompleteSentinelGenesisDelivery =
        onCompleteSentinelGenesisDelivery;
    return props;
  });

  type JoinIdentityProps = Partial<
    Pick<ComponentProps<typeof LoginExistingKeyringPaths>, "onUseEnrollmentCode">
  >;
  const joinIdentityProps = $derived.by(() => {
    const props: JoinIdentityProps = {};
    // Sentinel apps join through their own invitation ceremony.
    if (onUseEnrollmentCode && appKind !== VaultApplication.Sentinel)
      props.onUseEnrollmentCode = onUseEnrollmentCode;
    return props;
  });

  const isBusy = $derived(isVerifying || isInitializing);
  /** Simple and unified apps start with one name field; Sentinel keeps its ceremony. */
  const quickStart = $derived(
    appKind !== VaultApplication.Sentinel &&
      !sentinelInvitationRequest.trim() &&
      !sentinelOnboardingPackage.trim() &&
      sentinelGenesisPhase === SentinelGenesisPhase.Inactive,
  );
  let wizardStep = $state<VaultCreationWizardStep>(
    VaultCreationWizardStep.Choose,
  );
  let chosenPath = $state<ChosenVaultPath>(ChosenVaultPath.Undecided);
  let sentinelName = $state("");
  let sentinelDashboardState = $state<SentinelDashboardChoice>({
    kind: SentinelDashboardChoiceKind.NotChosen,
  });
  const hostPasskeyPrompt = getContext<Attachment<HTMLElement>>(PasskeyAuthOverlay);

  function finishSentinelInvitation(): void {
    chosenPath = ChosenVaultPath.Undecided;
    wizardStep = VaultCreationWizardStep.Choose;
    onFinishSentinelInvitation?.();
  }
  let sentinelParticipantCount = $state(3);
  let sentinelThreshold = $state(2);
  let sentinelActionBusy = $state(false);
  let initiatorFingerprint = $state("");
  let initiatorKeyLoading = $state(false);
  let initiatorPasskeyRequested = $state(false);
  let importedParticipantResponse = $state("");

  function participantActionFailure(): SentinelActionResult<SentinelGenesisParticipantResponseOutcome> {
    return err(
      new VaultStorageFailure(VaultStorageFailureKind.SentinelActionUnavailable),
    );
  }

  function addCardParticipant(
    request: SentinelParticipation,
  ): Promise<SentinelActionResult<SentinelGenesisParticipantResponseOutcome>> {
    return onAddSentinelGenesisParticipantResponse
      ? onAddSentinelGenesisParticipantResponse(request)
      : Promise.resolve(participantActionFailure());
  }

  function addTerminalParticipant(
    payload: string,
  ): Promise<SentinelActionResult<SentinelGenesisParticipantResponseOutcome>> {
    const terminalParticipantRequest: SentinelGenesisParticipation = {
      payload,
    };
    return onAddSentinelGenesisParticipantResponse
      ? onAddSentinelGenesisParticipantResponse(terminalParticipantRequest)
      : Promise.resolve(participantActionFailure());
  }

  $effect(() => {
    if (
      sentinelOnboardingPackage.trim() &&
      wizardStep === VaultCreationWizardStep.Choose
    ) {
      chosenPath = ChosenVaultPath.Join;
      wizardStep = VaultCreationWizardStep.Join;
    }
  });

  $effect(() => {
    const invitation = sentinelInvitationRequest.trim();
    if (!invitation || wizardStep !== VaultCreationWizardStep.Choose) return;
    chosenPath = ChosenVaultPath.Join;
    wizardStep = VaultCreationWizardStep.Join;
  });

  $effect(() => {
    const response = sentinelParticipantResponse.trim();
    if (
      !response ||
      response === importedParticipantResponse ||
      sentinelGenesisPhase !== SentinelGenesisPhase.CollectingParticipants ||
      sentinelDashboardState.kind !== SentinelDashboardChoiceKind.Chosen ||
      sentinelDashboardState.dashboard !== SentinelDashboard.Terminal ||
      !onAddSentinelGenesisParticipantResponse
    ) {
      return;
    }
    importedParticipantResponse = response;
    const participantRequest: Parameters<
      NonNullable<typeof onAddSentinelGenesisParticipantResponse>
    >[0] = { payload: response };
    void onAddSentinelGenesisParticipantResponse(participantRequest);
  });

  $effect(() => {
    if (sentinelGenesisPhase === SentinelGenesisPhase.Complete) {
      sentinelDashboardState = { kind: SentinelDashboardChoiceKind.NotChosen };
      return;
    }
    if (sentinelGenesisPhase !== SentinelGenesisPhase.Inactive) {
      if (
        sentinelDashboardState.kind === SentinelDashboardChoiceKind.NotChosen
      ) {
        sentinelDashboardState = {
          kind: SentinelDashboardChoiceKind.Chosen,
          dashboard: SentinelDashboard.CardStack,
        };
      }
      wizardStep = VaultCreationWizardStep.SentinelCeremony;
      chosenPath = ChosenVaultPath.Sentinel;
    }
  });

  const sentinelNameReady = $derived(sentinelName.trim().length > 0);
  const sentinelPolicyRequest = $derived<
    Parameters<typeof evaluate_sentinel_policy_draft>[0]
  >({
    participants: sentinelParticipantCount,
    threshold: sentinelThreshold,
  });
  const sentinelPolicy = $derived(
    evaluate_sentinel_policy_draft(sentinelPolicyRequest),
  );
  const sentinelPolicyValid = $derived(
    sentinelPolicy.admission.kind === "accepted",
  );
  const activeDashboard = $derived.by((): SentinelDashboardChoice => {
    switch (wizardStep) {
      case VaultCreationWizardStep.SentinelPolicy:
      case VaultCreationWizardStep.SentinelCeremony:
        return sentinelDashboardState;
      case VaultCreationWizardStep.Choose:
      case VaultCreationWizardStep.SentinelDashboard:
      case VaultCreationWizardStep.Join:
        return { kind: SentinelDashboardChoiceKind.NotChosen };
    }
  });
  const sentinelGenesisInvitationLink = $derived(
    (() => {
      const linkArgs: Parameters<
        typeof sentinelGenesisBrowser.buildSentinelGenesisRequestLink
      >[0] = {
        requestJson: sentinelGenesisRequest,
      };
      return sentinelGenesisBrowser.buildSentinelGenesisRequestLink(linkArgs);
    })(),
  );
  const keyringRecoveryDescription = $derived(
    appKind === VaultApplication.Simple
      ? vault.t(I18N_KEYS.LoginPathCloudDescriptionSimple)
      : appKind === VaultApplication.Sentinel
        ? vault.t(I18N_KEYS.LoginPathCloudDescriptionSentinel)
        : vault.t(I18N_KEYS.LoginPathCloudDescription),
  );

  $effect(() => {
    const deviceProtectionReady = vault.deviceProtectionReady;
    if (
      initiatorPasskeyRequested &&
      deviceProtectionReady &&
      activeDashboard.kind === SentinelDashboardChoiceKind.Chosen &&
      sentinelGenesisPhase === SentinelGenesisPhase.Inactive &&
      !initiatorFingerprint &&
      !initiatorKeyLoading &&
      !isBusy
    ) {
      void prepareInitiatorDeviceKeys();
    }
  });
  const canGoBack = $derived(
    wizardStep === VaultCreationWizardStep.SentinelDashboard ||
      wizardStep === VaultCreationWizardStep.SentinelPolicy ||
      wizardStep === VaultCreationWizardStep.Join,
  );

  const stepIndex = $derived.by(() => {
    switch (wizardStep) {
      case VaultCreationWizardStep.Choose:
        return 0;
      case VaultCreationWizardStep.SentinelDashboard:
      case VaultCreationWizardStep.SentinelPolicy:
      case VaultCreationWizardStep.Join:
      case VaultCreationWizardStep.SentinelCeremony:
        return 1;
    }
  });

  // Simple and unified apps create through FirstVaultStart; this chooser
  // carries the Sentinel paths and invitation flows.
  const progressSteps = $derived.by(() => {
    const choose = vault.t(I18N_KEYS.LoginLandingStepChoose);
    if (chosenPath === ChosenVaultPath.Sentinel) {
      return [choose, vault.t(I18N_KEYS.LoginLandingStepSentinel)];
    }
    if (chosenPath === ChosenVaultPath.Join) {
      return [choose, vault.t(I18N_KEYS.LoginLandingStepJoin)];
    }
    return [choose];
  });

  function chooseSentinelCreatePath() {
    vault.draftVaultType = VaultType.Sentinel;
    chosenPath = ChosenVaultPath.Sentinel;
    initiatorFingerprint = "";
    initiatorPasskeyRequested = false;
    sentinelDashboardState = { kind: SentinelDashboardChoiceKind.NotChosen };
    wizardStep = VaultCreationWizardStep.SentinelDashboard;
  }

  function chooseSentinelDashboard(dashboard: SentinelDashboard) {
    sentinelDashboardState = {
      kind: SentinelDashboardChoiceKind.Chosen,
      dashboard,
    };
    wizardStep = VaultCreationWizardStep.SentinelPolicy;
  }

  async function prepareInitiatorDeviceKeys() {
    if (
      initiatorKeyLoading ||
      initiatorFingerprint ||
      !onCreateSentinelGenesisPublicKeyAnnouncement
    )
      return;
    initiatorKeyLoading = true;
    try {
      const payload = await onCreateSentinelGenesisPublicKeyAnnouncement();
      if (payload.isErr()) {
        initiatorPasskeyRequested =
          payload.error.kind ===
          VaultStorageFailureKind.DeviceAuthorizationRequired;
        vault.errorMsg = vault.t(payload.error.translationKey);
        return;
      }
      try {
        initiatorFingerprint = sentinel_genesis_participant_fingerprint(
          payload.value,
        );
        initiatorPasskeyRequested = false;
      } catch {
        initiatorFingerprint = "";
        vault.errorMsg = vault.t(I18N_KEYS.LoginSentinelGenesisResponseFailed);
      }
    } finally {
      initiatorKeyLoading = false;
    }
  }

  // Bits UI owns the focus loop. Keep the background inaccessible to
  // assistive technology without clearing another surface's inert state.
  function isolateDashboard(node: HTMLElement) {
    const background = Array.from(
      document.body.querySelectorAll<HTMLElement>(
        ":scope > :not([inert], [data-passkey-overlay])",
      ),
    ).filter((sibling) => !sibling.contains(node));
    for (const sibling of background) sibling.inert = true;
    node.querySelector<HTMLElement>("[data-sentinel-dashboard-focus]")?.focus();
    return () => {
      for (const sibling of background) sibling.inert = false;
    };
  }

  function goBack() {
    if (wizardStep === VaultCreationWizardStep.SentinelCeremony) return;
    if (
      wizardStep === VaultCreationWizardStep.Join &&
      sentinelInvitationRequest.trim()
    ) {
      finishSentinelInvitation();
      return;
    }
    if (wizardStep === VaultCreationWizardStep.Join) {
      chosenPath = ChosenVaultPath.Undecided;
      wizardStep = VaultCreationWizardStep.Choose;
      return;
    }
    if (wizardStep === VaultCreationWizardStep.SentinelDashboard) {
      sentinelDashboardState = { kind: SentinelDashboardChoiceKind.NotChosen };
      chosenPath = ChosenVaultPath.Undecided;
      wizardStep = VaultCreationWizardStep.Choose;
      return;
    }
    if (wizardStep === VaultCreationWizardStep.SentinelPolicy) {
      const dashboardChoice = sentinelDashboardState;
      sentinelDashboardState = { kind: SentinelDashboardChoiceKind.NotChosen };
      wizardStep = VaultCreationWizardStep.SentinelDashboard;
      // The chooser is remounted, so the original trigger no longer exists.
      switch (dashboardChoice.kind) {
        case SentinelDashboardChoiceKind.NotChosen:
          return;
        case SentinelDashboardChoiceKind.Chosen:
          void focusAfterRender(`sentinel-dashboard-${dashboardChoice.dashboard}`);
      }
    }
  }

  async function startSentinelGenesis(): Promise<boolean> {
    if (
      !sentinelNameReady ||
      !sentinelPolicyValid ||
      isBusy ||
      sentinelActionBusy
    ) {
      return false;
    }
    sentinelActionBusy = true;
    try {
      const onStartSentinelGenesisArgs: Parameters<
        typeof onStartSentinelGenesis
      >[0] = {
        label: sentinelName.trim(),
        participantCount: sentinelParticipantCount,
        threshold: sentinelThreshold,
      };
      const started = await onStartSentinelGenesis(onStartSentinelGenesisArgs);
      if (started !== false) {
        wizardStep = VaultCreationWizardStep.SentinelCeremony;
        return true;
      }
      return false;
    } finally {
      sentinelActionBusy = false;
    }
  }
</script>

{#snippet dashboardUtilities()}
  {#if utilities}
    <div class="mx-auto mb-2 w-full max-w-[var(--setup-max-width)]">
      {@render utilities()}
    </div>
  {/if}
{/snippet}

{#if !quickStart && activeDashboard.kind === SentinelDashboardChoiceKind.Chosen}
  {@const dashboard = activeDashboard.dashboard}
  <Dialog.Root open>
    <Dialog.Portal>
      <Dialog.Content
        class={[
          "fixed inset-0 z-40 w-full overflow-y-auto bg-background contain-none! animate-in fade-in duration-300",
          dashboard === SentinelDashboard.Terminal && "font-mono text-terminal",
          dashboard === SentinelDashboard.CardStack && "text-foreground [background-image:var(--stack-light)]",
        ]}
        data-testid="login-create-vault-chooser"
        data-sentinel-dashboard={dashboard}
        aria-label={vault.t(I18N_KEYS.LoginSentinelDashboardWorkspaceEyebrow)}
        escapeKeydownBehavior="ignore"
        interactOutsideBehavior="ignore"
        {@attach hostPasskeyPrompt}
        {@attach isolateDashboard}
      >
        {@render dashboardUtilities()}
        <SentinelDashboardSurface
          {vault}
          {dashboard}
          bind:name={sentinelName}
          bind:participantCount={sentinelParticipantCount}
          bind:threshold={sentinelThreshold}
          status={sentinelGenesisPhase}
          request={sentinelGenesisInvitationLink}
          participantResponse={sentinelParticipantResponse}
          participants={sentinelGenesisParticipants}
          deliveries={sentinelGenesisDeliveries}
          isBusy={isBusy || sentinelActionBusy}
          {initiatorFingerprint}
          initiatorKeyLoading={initiatorKeyLoading || isBusy}
          onPrepareInitiator={prepareInitiatorDeviceKeys}
          onBack={goBack}
          onStart={startSentinelGenesis}
          onAddCardParticipant={addCardParticipant}
          onAddTerminalParticipant={addTerminalParticipant}
          {...dashboardOptionalProps}
        />
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>
{:else}
  <div class="w-full animate-in fade-in duration-300" data-testid="login-create-vault-chooser">
    {#if quickStart}
      <FirstVaultStart
        {...utilities ? { utilities } : {}}
        bind:returning
        {vault}
        {isBusy}
        {isVerifying}
        onCreate={onCreateDeviceVault}
        {onConnectStorage}
        {...joinIdentityProps}
      />
    {:else}
      {@render dashboardUtilities()}
      <section class="relative mx-auto w-full">
        <ol class="space-y-4">
          {#each progressSteps as label, index (`${chosenPath}-${label}`)}
            <li class="flex items-start gap-4">
              <span
                class={[
                  "mt-0.5 grid size-7 shrink-0 place-items-center font-mono text-xs font-bold",
                  index < stepIndex
                    ? "bg-success text-background"
                    : index === stepIndex
                      ? "bg-foreground text-background"
                      : "bg-muted text-muted-foreground",
                ]}
              >
                {#if index < stepIndex}
                  <Check class="size-3.5" />
                {:else}
                  {index + 1}
                {/if}
              </span>
              <div class="min-w-0 flex-1">
                <p
                  class={[
                    "text-base",
                    index === stepIndex
                      ? "font-semibold text-foreground"
                      : "text-muted-foreground",
                  ]}
                >
                  {label}
                </p>

                {#if index === stepIndex && wizardStep === VaultCreationWizardStep.Choose}
                  <section
                    class="mt-3 space-y-3"
                    data-testid="landing-auth-step-choose"
                  >
                    <div
                      class="space-y-3"
                      data-testid="get-started-path-chooser"
                    >
                      <div
                        class="grid gap-2"
                        data-testid="get-started-path-list"
                      >
                        {#if appKind !== VaultApplication.Simple}
                          <button
                            type="button"
                            class="grid grid-cols-[auto_1fr_auto] items-center gap-3 nk-frame-nick nk-frame-interactive px-4 py-3 text-left text-foreground disabled:opacity-60"
                            data-testid="get-started-path-sentinel"
                            disabled={isBusy}
                            onclick={chooseSentinelCreatePath}
                          >
                            <span
                              class="nk-tile border-foreground bg-foreground text-background"
                            >
                              <Users class="size-4" />
                            </span>
                            <span class="min-w-0">
                              <span class="block text-sm font-semibold">
                                {vault.t(
                                  I18N_KEYS.LoginGetStartedPathSentinelTitle,
                                )}
                              </span>
                              <span
                                class="mt-1 block text-xs leading-snug text-muted-foreground"
                              >
                                {vault.t(
                                  I18N_KEYS.LoginGetStartedPathSentinelDescription,
                                )}
                              </span>
                            </span>
                            <ArrowRight
                              class="nk-action-arrow size-4"
                              aria-hidden="true"
                            />
                          </button>
                        {/if}
                      </div>

                    </div>
                  </section>
                {:else if index === stepIndex && wizardStep === VaultCreationWizardStep.SentinelDashboard}
                  <section
                    class="mt-4 space-y-4"
                    data-testid="sentinel-dashboard-choice"
                  >
                    <p
                      class="text-sm leading-6 text-pretty text-muted-foreground"
                    >
                      {(() => {
                        const tArgs3: Parameters<typeof vault.t>[0] = {
                          key: I18N_KEYS.LoginSentinelDashboardChoiceDescription,
                          replacements: {
                            name: sentinelName.trim(),
                          },
                        };
                        return vault.t(tArgs3);
                      })()}
                    </p>
                    <div class="grid gap-3 sm:grid-cols-2">
                      <button
                        type="button"
                        class="group rounded-xl border border-border bg-background p-4 text-left transition hover:border-foreground/40 hover:shadow-md disabled:opacity-60"
                        id="sentinel-dashboard-card-stack"
                        data-testid="sentinel-dashboard-card-stack"
                        disabled={isBusy}
                        onclick={() =>
                          chooseSentinelDashboard(
                            SentinelDashboard.CardStack,
                          )}
                      >
                        <span
                          class="mb-4 grid size-10 place-items-center rounded-lg bg-foreground text-background"
                        >
                          <Layers3 class="size-5" />
                        </span>
                        <span
                          class="block text-sm font-semibold text-foreground"
                        >
                          {vault.t(
                            I18N_KEYS.LoginSentinelDashboardCardStackTitle,
                          )}
                        </span>
                        <span
                          class="mt-1 block text-xs leading-5 text-muted-foreground"
                        >
                          {vault.t(
                            I18N_KEYS.LoginSentinelDashboardCardStackDescription,
                          )}
                        </span>
                      </button>
                      <button
                        type="button"
                        class="group rounded-xl border border-border bg-background p-4 text-left text-terminal transition hover:border-terminal/60 hover:shadow-md disabled:opacity-60"
                        id="sentinel-dashboard-terminal"
                        data-testid="sentinel-dashboard-terminal"
                        disabled={isBusy}
                        onclick={() =>
                          chooseSentinelDashboard(
                            SentinelDashboard.Terminal,
                          )}
                      >
                        <span
                          class="mb-4 grid size-10 place-items-center rounded-lg border border-terminal/30 bg-terminal/10"
                        >
                          <Terminal class="size-5" />
                        </span>
                        <span class="block font-mono text-sm font-semibold">
                          {vault.t(
                            I18N_KEYS.LoginSentinelDashboardTerminalTitle,
                          )}
                        </span>
                        <span
                          class="mt-1 block font-mono text-xs leading-5 text-muted-foreground"
                        >
                          {vault.t(
                            I18N_KEYS.LoginSentinelDashboardTerminalDescription,
                          )}
                        </span>
                      </button>
                    </div>
                  </section>
                {/if}
              </div>
            </li>
          {/each}
        </ol>
        {#if wizardStep === VaultCreationWizardStep.Choose}
          <LoginExistingKeyringPaths
            {vault}
            {isBusy}
            {isVerifying}
            restoreDescription={keyringRecoveryDescription}
            {onConnectStorage}
            {...joinIdentityProps}
          />
        {/if}

        {#if wizardStep === VaultCreationWizardStep.Join}
          {#key sentinelInvitationRequest}
            <SentinelGenesisJoinFlow
              {vault}
              {isBusy}
              {sentinelInvitationRequest}
              {sentinelParticipantResponsePending}
              {sentinelOnboardingPackage}
              {...joinFlowOptionalProps}
              onFinishSentinelInvitation={finishSentinelInvitation}
            />
          {/key}
        {/if}

        {#if canGoBack}
          <div class="mt-8">
            <BackButton
              label={vault.t(I18N_KEYS.CommonBack)}
              testId="create-vault-wizard-back"
              disabled={isBusy || sentinelActionBusy}
              onBack={goBack}
            />
          </div>
        {/if}
      </section>

      <div class="mx-auto mt-6 w-full max-w-6xl">
        <SentinelUnlockParticipantHelper {vault} disabled={isBusy} expanded />
      </div>
    {/if}
  </div>
{/if}
