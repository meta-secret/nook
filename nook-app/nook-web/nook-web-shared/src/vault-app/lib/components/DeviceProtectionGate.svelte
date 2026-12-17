<script lang="ts">
  import WelcomeProtectionActions from './login/WelcomeProtectionActions.svelte'
  import { focusAfterRender } from './login/focus-after-render'
  import WordPinForm from './WordPinForm.svelte'
  import { FormControlFocus } from '$lib/components/ui/form-control-focus.svelte'
  import { Input } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
  import { DeviceProtectionStatus } from '$app-wasm'
  import { deviceKeySetupNeeded } from '$lib/vault/device-key-unlock'
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import {
    ArrowDown,
    ChevronDown,
    ChevronRight,
    Fingerprint,
    KeyRound,
    Plus,
    ShieldCheck,
    TriangleAlert,
  } from '@lucide/svelte'
  import { onDestroy, tick, untrack, type Snippet } from 'svelte'
  import * as deviceProtectionActions from '$lib/vault/device-protection.svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import { Button } from '$lib/components/ui/button'
  import OptionDivider from './provider-vaults/OptionDivider.svelte'
  import DeviceModeSelect from '$lib/components/DeviceModeSelect.svelte'
  import DeviceRecoveryAction from '$lib/components/DeviceRecoveryAction.svelte'
  import { DeviceRecoveryKind } from './device-recovery'
  import {
    DeviceProtectionGateFrame,
    DeviceProtectionSetupWorkflow,
  } from './device-protection-gate-state'
  import {
    Card,
    CardContent,
    CardDescription,
    CardHeader,
    CardTitle,
  } from '$lib/components/ui/card'

  let {
    vault,
    frame,
    creationOnly,
    initializeSession,
    recoveryAppId,
    firstRunContext,
    onWelcomeReturning,
    expanded = $bindable(false),
    onBeforeProtectionAction,
    onProtectionActionSettled,
    onProtectionReady,
  }: {
    vault: VaultState
    frame: DeviceProtectionGateFrame
    creationOnly: boolean
    initializeSession: boolean
    recoveryAppId: string
    firstRunContext?: Snippet
    onWelcomeReturning?: () => void
    expanded?: boolean
    onBeforeProtectionAction: () => void
    onProtectionActionSettled?: () => void
    onProtectionReady: () => void
  } = $props()
  const driveInvitation = $derived(frame === DeviceProtectionGateFrame.DriveInvitation)
  const invitation = $derived(driveInvitation || frame === DeviceProtectionGateFrame.Invitation)
  const onboarding = $derived(
    frame === DeviceProtectionGateFrame.Onboarding ||
      invitation ||
      frame === DeviceProtectionGateFrame.FirstRun,
  )
  const invited = $derived(
    invitation &&
      !creationOnly &&
      deviceKeySetupNeeded(vault.deviceProtectionStatus),
  )
  const firstRunChoices = $derived(
    frame === DeviceProtectionGateFrame.FirstRun &&
      !creationOnly &&
      deviceKeySetupNeeded(vault.deviceProtectionStatus),
  )
  const existingChoice = new FormControlFocus<HTMLButtonElement>()
  const addDeviceChoice = new FormControlFocus<HTMLButtonElement>()
  const chooseCreation = new FormControlFocus<HTMLButtonElement>()
  const needsSetup = $derived(
    creationOnly || deviceKeySetupNeeded(vault.deviceProtectionStatus),
  )
  let choosingWordPin = $state(false)
  const wordPinUnlock = $derived(!creationOnly && vault.deviceProtectionStatus === DeviceProtectionStatus.WordPin)
  const wordPinActive = $derived(!driveInvitation && ((needsSetup && choosingWordPin) || wordPinUnlock))

  // Retry belongs to a single welcome screen and session. Moving into
  // settings is harmless, but a new protection action supersedes it.
  let incompleteEpoch = $state<number>()
  const registrationIncomplete = $derived(
    incompleteEpoch !== undefined && incompleteEpoch === vault.sessionEpoch && !vault.errorMsg,
  )
  let mounted = true
  onDestroy(() => { mounted = false })

  function chooseWordPin(): void {
    incompleteEpoch = undefined
    vault.dismissError()
    choosingWordPin = true
  }

  function cancelWordPin(): void {
    choosingWordPin = false
    if (onWelcomeReturning) void focusAfterRender('device-protection-word-pin-choice')
  }

  function submitWordPin(request: deviceProtectionActions.WordPinRequest): Promise<void> {
    return completeProtectionAction(() =>
      new deviceProtectionActions.DeviceProtectionActions(vault).authorizeWordPin(request),
    )
  }

  let enrollmentForm = $state<HTMLFormElement>()
  const enrollmentId = $props.id()
  let enrolling = $state(false)
  let passkeyLabel = $state('')
  let setupWorkflow = $state(
    untrack(() =>
      creationOnly || onboarding
        ? DeviceProtectionSetupWorkflow.Create
        : DeviceProtectionSetupWorkflow.Authenticate,
    ),
  )

  type ProtectionAction =
    () => Promise<deviceProtectionActions.DeviceProtectionActionOutcome>
  type ProtectionAttempt = {
    action: ProtectionAction
    retryChoice: FormControlFocus<HTMLButtonElement>
  }

  async function completeProtectionAction(
    attempt: ProtectionAction | ProtectionAttempt,
  ): Promise<void> {
    const { action, retryChoice } =
      typeof attempt === 'function'
        ? { action: attempt, retryChoice: existingChoice }
        : attempt
    const epoch = vault.sessionEpoch
    incompleteEpoch = undefined
    onBeforeProtectionAction()
    try {
      const outcome = await action()
      switch (outcome) {
        case deviceProtectionActions.DeviceProtectionActionOutcome.Ready:
          onProtectionReady()
          break
        case deviceProtectionActions.DeviceProtectionActionOutcome.RegistrationIncomplete:
          if (mounted && onWelcomeReturning && firstRunChoices && epoch === vault.sessionEpoch) {
            incompleteEpoch = epoch
          }
          break
        case deviceProtectionActions.DeviceProtectionActionOutcome.Incomplete:
          break
        case deviceProtectionActions.DeviceProtectionActionOutcome
          .PasskeyNotAllowed:
          // A closed picker never proves that no passkey exists, so it never
          // starts creating one: the not-found step offers the choice in its
          // own words. Looking again from there keeps the notice instead.
          if (onboarding) {
            vault.errorMsg = vault.t(I18N_KEYS.DeviceProtectionNotFoundTitle)
            await tick()
            retryChoice.focus()
            break
          }
          if (setupWorkflow !== DeviceProtectionSetupWorkflow.NotFound) {
            setupWorkflow = DeviceProtectionSetupWorkflow.NotFound
            vault.dismissError()
          }
          break
      }
    } finally {
      onProtectionActionSettled?.()
    }
  }

  async function toggleEnrollment(open: boolean): Promise<void> {
    enrolling = open
    vault.dismissError()
    await tick()
    if (open) {
      enrollmentForm?.querySelector<HTMLInputElement>('input:checked')?.focus()
    } else {
      chooseCreation.focus()
    }
  }

  async function welcomePasskey(action: () => Promise<void>, control: string): Promise<void> {
    if (vault.isVerifying || vault.isInitializing) return
    const epoch = vault.sessionEpoch
    await action()
    await tick()
    if (mounted && epoch === vault.sessionEpoch && firstRunChoices && !vault.isVerifying) {
      document.getElementById(control)?.focus()
    }
  }

  function createPasskey(): Promise<void> {
    return completeProtectionAction(() => {
      const actions = new deviceProtectionActions.DeviceProtectionActions(vault)
      const request: Parameters<typeof actions.setupDeviceProtection>[0] = {
        ...(firstRunChoices && onWelcomeReturning ? { welcomeRegistration: true } : {}),
        passkeyLabel,
        deviceMode: vault.draftDeviceMode,
        initializeSession: initializeSession && !creationOnly,
      }
      return actions.setupDeviceProtection(request)
    })
  }

  function addInvitedDevice(): Promise<void> {
    const attempt: ProtectionAttempt = {
      action: () =>
        new deviceProtectionActions.DeviceProtectionActions(
          vault,
        ).setupInvitedDeviceWithPasskey(),
      retryChoice: addDeviceChoice,
    }
    return completeProtectionAction(attempt)
  }

  function useExisting(): Promise<void> {
    return completeProtectionAction(() =>
      new deviceProtectionActions.DeviceProtectionActions(
        vault,
      ).recoverDeviceProtectionWithPasskey(),
    )
  }
</script>

<Card
  class={onboarding
    ? 'onboarding-protection w-full min-w-0 gap-0 border-0 bg-transparent p-0 shadow-none'
    : `w-full gap-4 rounded-none border-0 bg-transparent shadow-none animate-in fade-in duration-300 ${frame === DeviceProtectionGateFrame.Embedded ? 'max-w-md py-0' : 'mx-auto max-w-lg py-5'}`}
  data-frame={frame}
  data-testid="device-protection-gate"
>
  {#if !wordPinActive && !onboarding && frame !== DeviceProtectionGateFrame.Embedded}
    <CardHeader class="gap-2 text-center">
      <!-- The step counter belongs to the two-step vault setup flow; a host that
         already frames this gate in its own narrative shows no step. -->
      {#if frame === DeviceProtectionGateFrame.SetupStep}
        <p
          class="text-xs font-medium tracking-wide text-muted-foreground uppercase"
          data-testid="device-protection-step"
        >
          {vault.t(I18N_KEYS.DeviceProtectionStepLabel)}
        </p>
      {/if}
      <div class="nk-tile nk-tile-lg mx-auto text-foreground">
        {#if needsSetup}
          <ShieldCheck class="size-6" />
        {:else}
          <KeyRound class="size-6" />
        {/if}
      </div>
      <CardTitle data-testid="device-protection-title">
        {vault.t(I18N_KEYS.DeviceProtectionTitle)}
      </CardTitle>
      <CardDescription class="leading-snug">
        {#if vault.deviceProtectionStatus === DeviceProtectionStatus.Passkey}
          {vault.t(I18N_KEYS.DeviceProtectionUnlockDescription)}
        {:else if vault.deviceProtectionStatus === DeviceProtectionStatus.Error}
          {vault.t(I18N_KEYS.DeviceProtectionUnavailableDescription)}
        {:else}
          {vault.t(I18N_KEYS.DeviceProtectionSetupDescription)}
        {/if}
      </CardDescription>
    </CardHeader>
  {/if}

  <!-- Embedded in a host's own column, the content keeps that column's edge. -->
  <CardContent
    class="space-y-3 {onboarding || frame === DeviceProtectionGateFrame.Embedded
      ? 'px-0'
      : ''}"
  >
    {#if wordPinActive}
      {#key vault.sessionEpoch}
        <WordPinForm
          {vault}
          operation={wordPinUnlock
            ? deviceProtectionActions.WordPinOperation.Unlock
            : deviceProtectionActions.WordPinOperation.Enroll}
          initializeSession={initializeSession && !creationOnly}
          onSubmit={submitWordPin}
          onCancel={cancelWordPin}
        />
      {/key}
    {:else if needsSetup}
      {#if setupWorkflow === DeviceProtectionSetupWorkflow.Authenticate}
        <div
          class="space-y-4"
          data-testid="device-protection-authenticate-workflow"
        >
          <!-- Embedded in a step that already says what the passkey is for,
               the button needs no hint of its own. -->
          {#if frame !== DeviceProtectionGateFrame.Embedded}
            <p class="text-center text-sm text-muted-foreground">
              {vault.t(I18N_KEYS.DeviceProtectionExistingPasskeyHint)}
            </p>
          {/if}
          <Button
            class="w-full"
            disabled={vault.isVerifying}
            data-testid="device-protection-use-existing-choice"
            onclick={useExisting}
          >
            <KeyRound class="size-4" />
            {vault.isVerifying
              ? vault.t(I18N_KEYS.DeviceProtectionAuthorizing)
              : vault.t(I18N_KEYS.DeviceProtectionExistingPasskeyAction)}
          </Button>
          <div class="grid justify-items-center gap-2 pt-2">
            <span class="text-xs text-muted-foreground">
              {vault.t(I18N_KEYS.DeviceProtectionNewPasskeyAlternative)}
            </span>
            <Button
              class="min-w-44 bg-accent/50 text-foreground hover:bg-accent"
              variant="ghost"
              size="sm"
              disabled={vault.isVerifying}
              data-testid="device-protection-create-new-choice"
              onclick={() => {
                setupWorkflow = DeviceProtectionSetupWorkflow.Create
                vault.dismissError()
              }}
            >
              <Plus class="size-4" />
              {vault.t(I18N_KEYS.DeviceProtectionNewPasskeyAlternativeAction)}
            </Button>
          </div>
        </div>
      {:else if setupWorkflow === DeviceProtectionSetupWorkflow.NotFound}
        <div
          class="space-y-4"
          data-testid="device-protection-not-found-workflow"
        >
          <div
            class="nk-banner nk-banner-destructive flex gap-3 px-4 py-3"
            role="alert"
            data-testid="device-protection-not-found-alert"
          >
            <TriangleAlert
              class="mt-0.5 size-4 shrink-0 text-destructive"
              aria-hidden="true"
            />
            <div class="space-y-1">
              <p class="text-sm font-medium text-destructive">
                {vault.t(I18N_KEYS.DeviceProtectionNotFoundTitle)}
              </p>
              <p class="text-sm text-foreground/80">
                {vault.t(I18N_KEYS.DeviceProtectionNotFoundDescription)}
              </p>
            </div>
          </div>
          <div class="space-y-2">
            <p
              class="nk-label nk-guide-cue flex items-center gap-1.5"
              data-testid="device-protection-next-step"
            >
              <ArrowDown class="size-3.5" aria-hidden="true" />
              {vault.t(I18N_KEYS.DeviceProtectionNextStep)}
            </p>
            <div class="nk-guide">
              <Button
                class="w-full"
                disabled={vault.isVerifying}
                data-testid="device-protection-create-new-choice"
                onclick={() => {
                  setupWorkflow = DeviceProtectionSetupWorkflow.Create
                  vault.dismissError()
                }}
                {@attach (button: HTMLButtonElement) => button.focus()}
              >
                <KeyRound class="size-4" />
                {vault.t(I18N_KEYS.DeviceProtectionNewPasskeyAlternativeAction)}
              </Button>
            </div>
          </div>
          <p class="text-center text-xs text-muted-foreground">
            {vault.t(I18N_KEYS.DeviceProtectionPasskeyElsewhere)}
            <Button
              class="h-auto px-1 py-0 text-xs text-foreground/80 hover:bg-accent/50 hover:text-foreground"
              variant="ghost"
              size="sm"
              disabled={vault.isVerifying}
              data-testid="device-protection-use-existing-choice"
              onclick={useExisting}
            >
              {vault.isVerifying
                ? vault.t(I18N_KEYS.DeviceProtectionAuthorizing)
                : vault.t(I18N_KEYS.DeviceProtectionUseExisting)}
            </Button>
          </p>
        </div>
      {:else}
        <div
          class="create-workflow {onboarding ? 'grid gap-2' : 'space-y-4'}"
          data-testid="device-protection-create-workflow"
        >
          {#snippet reusePasskey()}
            <Button
              variant="setup-secondary"
              {@attach existingChoice.attach}
              disabled={vault.isVerifying}
              data-testid="device-protection-use-existing-choice"
              {...invited ? { 'aria-describedby': enrollmentId + '-restore' } : {}}
              onclick={useExisting}
              >{vault.t(
                invited
                  ? I18N_KEYS.ReceiverRestoreDevice
                  : I18N_KEYS.FirstRunGuideUseExistingPasskey,
              )}</Button
            >
          {/snippet}
          {#snippet enrollmentFields()}
            <DeviceModeSelect
              {vault}
              {onboarding}
              id="device-protection-mode"
              disabled={vault.isVerifying}
            />
            <div class="space-y-2">
              <Label
                variant="block"
                for="device-protection-label"
              >
                {vault.t(I18N_KEYS.DeviceProtectionPasskeyLabel)}
              </Label>
              <Input
                id="device-protection-label"
                variant={onboarding ? 'setup' : 'rounded'}
                class="w-full"
                type="text"
                autocomplete="off"
                placeholder={vault.t(
                  I18N_KEYS.DeviceProtectionPasskeyLabelPlaceholder,
                )}
                bind:value={passkeyLabel}
                disabled={vault.isVerifying}
                data-testid="device-protection-label-input"
              />
            </div>
          {/snippet}
          {#if onboarding}
            {#if firstRunChoices && onWelcomeReturning}
              <WelcomeProtectionActions
                {vault}
                bind:expanded
                {registrationIncomplete}
                disabled={vault.isVerifying || vault.isInitializing}
                onCreate={() => void welcomePasskey(createPasskey, 'device-protection-setup-btn')}
                onExisting={() => void welcomePasskey(useExisting, 'device-protection-use-existing-choice')}
                onWordPin={chooseWordPin}
                onReturning={onWelcomeReturning}
                {enrollmentFields}
              />
            {:else if firstRunChoices}
              {@render firstRunContext?.()}
              <div class="passkey-choices">
                <form
                  class="choice-card create-card"
                  aria-label={vault.t(I18N_KEYS.DeviceProtectionSetupAction)}
                  data-testid="device-protection-enrollment-form"
                  onsubmit={(event) => {
                    event.preventDefault()
                    if (!vault.isVerifying) void createPasskey()
                  }}
                >
                  <Button
                    type="submit"
                    variant="plain"
                    class="choice-main"
                    disabled={vault.isVerifying}
                    aria-describedby={enrollmentId + '-create-hint'}
                    aria-labelledby={enrollmentId + '-new'}
                    data-testid="device-protection-setup-btn"
                  >
                    <span class="choice-icon"><Fingerprint size={22} aria-hidden="true" /></span>
                    <span class="choice-text">
                      <strong id={enrollmentId + '-new'}>{vault.t(I18N_KEYS.DeviceProtectionSetupAction)}</strong>
                      <span id={enrollmentId + '-create-hint'}>{vault.t(I18N_KEYS.DeviceProtectionFirstRunCreateHint)}</span>
                    </span>
                    <ChevronRight class="choice-chevron" size={18} aria-hidden="true" />
                  </Button>
                  <div class="create-footer">
                    <Button
                      variant="plain"
                      class="passkey-options"
                      aria-controls={enrollmentId}
                      aria-expanded={enrolling}
                      disabled={vault.isVerifying}
                      data-testid="device-protection-options-toggle"
                      onclick={() => (enrolling = !enrolling)}
                    >
                      {vault.t(I18N_KEYS.DeviceProtectionOptions)}
                      <ChevronDown size={14} aria-hidden="true" />
                    </Button>
                    <div id={enrollmentId} hidden={!enrolling} data-testid="device-protection-options">
                      <div class="grid gap-3 pt-3">{@render enrollmentFields()}</div>
                    </div>
                  </div>
                </form>
                <OptionDivider {vault} />
                <Button
                  variant="plain"
                  {@attach existingChoice.attach}
                  class="choice-card choice-main existing-card"
                  disabled={vault.isVerifying}
                  aria-labelledby={enrollmentId + '-existing'}
                  aria-describedby={enrollmentId + '-existing-hint'}
                  data-testid="device-protection-use-existing-choice"
                  onclick={useExisting}
                >
                  <span class="choice-icon"><KeyRound size={18} aria-hidden="true" /></span>
                  <span class="choice-text">
                    <strong id={enrollmentId + '-existing'}>{vault.t(I18N_KEYS.DeviceProtectionExistingPasskeyAlternativeAction)}</strong>
                    <span id={enrollmentId + '-existing-hint'}>{vault.t(I18N_KEYS.DeviceProtectionFirstRunExistingHint)}</span>
                  </span>
                  <ChevronRight class="choice-chevron" size={16} aria-hidden="true" />
                </Button>
              </div>
            {:else if invited}
              <Button
                variant="setup"
                {@attach addDeviceChoice.attach}
                class="w-full"
                aria-describedby={enrollmentId + '-add'}
                disabled={vault.isVerifying}
                data-testid="receiver-add-new-device"
                onclick={addInvitedDevice}
                >{vault.t(I18N_KEYS.ReceiverAddNewDevice)}</Button
              >
              <p
                id={enrollmentId + '-add'}
                class="text-sm text-muted-foreground"
              >
                {vault.t(I18N_KEYS.ReceiverAddNewDeviceHint)}
              </p>
              <OptionDivider {vault} />
              {@render reusePasskey()}
              <p
                id={enrollmentId + '-restore'}
                class="text-sm text-muted-foreground"
              >
                {vault.t(I18N_KEYS.ReceiverRestoreDeviceHint)}
              </p>
              <Button
                variant="setup-secondary"
                {@attach chooseCreation.attach}
                class="enroll-disclosure"
                {...enrolling ? { 'aria-controls': enrollmentId } : {}}
                aria-expanded={enrolling}
                disabled={vault.isVerifying}
                data-testid="device-protection-create-new-choice"
                onclick={() => void toggleEnrollment(!enrolling)}
              >
                <span
                  >{vault.t(
                    I18N_KEYS.DeviceProtectionNewPasskeyAlternativeAction,
                  )}<span class="sr-only">
                    · {vault.t(I18N_KEYS.DeviceProtectionOptions)}</span
                  ></span
                >
                <ChevronDown size={16} aria-hidden="true" />
              </Button>
            {/if}
            {#if !firstRunChoices && (enrolling || creationOnly)}
              <form
                bind:this={enrollmentForm}
                id={enrollmentId}
                class="grid gap-4"
                aria-label={vault.t(
                  I18N_KEYS.DeviceProtectionNewPasskeyAlternativeAction,
                )}
                data-testid="device-protection-enrollment-form"
                onsubmit={(event) => {
                  event.preventDefault()
                  if (!vault.isVerifying) void createPasskey()
                }}
              >
                {@render enrollmentFields()}
                <Button
                  type="submit"
                  variant="setup"
                  class="w-full"
                  disabled={vault.isVerifying}
                  data-testid="device-protection-setup-btn"
                  >{vault.t(
                    I18N_KEYS.DeviceProtectionNewPasskeyAlternativeAction,
                  )}</Button
                >
                {#if !creationOnly && !invited}<Button
                    variant="setup-secondary"
                    disabled={vault.isVerifying}
                    data-testid="device-protection-cancel-enrollment"
                    onclick={() => void toggleEnrollment(false)}
                    >{vault.t(I18N_KEYS.CommonCancel)}</Button
                  >{/if}
              </form>
            {:else if !firstRunChoices && !invited}
              <Button
                variant="setup"
                {@attach chooseCreation.attach}
                class="w-full"
                disabled={vault.isVerifying}
                data-testid="device-protection-create-new-choice"
                onclick={() => void toggleEnrollment(true)}
                >{vault.t(
                  I18N_KEYS.DeviceProtectionNewPasskeyAlternativeAction,
                )}</Button
              >
              {@render reusePasskey()}
            {/if}
            {#if vault.isVerifying}
              <p
                class="text-center text-sm text-muted-foreground"
                role="status"
              >
                {vault.t(I18N_KEYS.DeviceProtectionAuthorizing)}
              </p>
            {/if}
          {:else}
            <Button
              class="w-full"
              disabled={vault.isVerifying}
              data-testid="device-protection-setup-btn"
              onclick={() => void createPasskey()}
            >
              {vault.isVerifying
                ? vault.t(I18N_KEYS.DeviceProtectionAuthorizing)
                : vault.t(I18N_KEYS.DeviceProtectionSetupAction)}
            </Button>
            <details data-testid="device-protection-options">
              <summary
                class="mx-auto w-fit cursor-pointer text-xs text-muted-foreground hover:text-foreground"
                data-testid="device-protection-options-toggle"
              >
                {vault.t(I18N_KEYS.DeviceProtectionOptions)}
              </summary>
              <div class="mt-4 space-y-4">{@render enrollmentFields()}</div>
            </details>
          {/if}
          {#if !driveInvitation && !onWelcomeReturning}
            <Button
              class="w-full whitespace-normal"
              variant="ghost"
              disabled={vault.isVerifying}
              data-testid="device-protection-word-pin-choice"
              onclick={chooseWordPin}
            >
              {vault.t(I18N_KEYS.DeviceProtectionWordPinChoice)}
            </Button>
          {/if}
          {#if !creationOnly && !onboarding}
            <div class="grid justify-items-center gap-2 pt-2">
              <span class="text-xs text-muted-foreground">
                {vault.t(I18N_KEYS.DeviceProtectionExistingPasskeyAlternative)}
              </span>
              <Button
                class="min-w-44 bg-accent/50 text-foreground hover:bg-accent"
                variant="ghost"
                size="sm"
                disabled={vault.isVerifying}
                data-testid="device-protection-use-existing-choice"
                onclick={useExisting}
              >
                <KeyRound class="size-4" />
                {vault.isVerifying
                  ? vault.t(I18N_KEYS.DeviceProtectionAuthorizing)
                  : vault.t(I18N_KEYS.DeviceProtectionExistingPasskeyAction)}
              </Button>
            </div>
          {/if}
        </div>
      {/if}
    {:else if vault.deviceProtectionStatus === DeviceProtectionStatus.Passkey}
      <Button
        class={onboarding ? 'device-setup-primary w-full' : 'w-full'}
        disabled={vault.isVerifying}
        data-testid="device-protection-unlock-btn"
        onclick={() =>
          void completeProtectionAction(() => {
            const unlockRequest: Parameters<
              deviceProtectionActions.DeviceProtectionActions['unlockDeviceProtection']
            >[0] = { initializeSession }
            return new deviceProtectionActions.DeviceProtectionActions(
              vault,
            ).unlockDeviceProtection(unlockRequest)
          })}
      >
        {vault.isVerifying
          ? vault.t(I18N_KEYS.DeviceProtectionAuthorizing)
          : vault.t(
              onboarding
                ? I18N_KEYS.FirstRunGuideUnlockPasskey
                : I18N_KEYS.DeviceProtectionUnlockAction,
            )}
      </Button>

      <DeviceRecoveryAction
        {vault}
        {onboarding}
        kind={DeviceRecoveryKind.Passkey}
        {recoveryAppId}
      />
    {:else if vault.deviceProtectionStatus === DeviceProtectionStatus.Error && !creationOnly}
      <DeviceRecoveryAction
        {vault}
        {onboarding}
        kind={DeviceRecoveryKind.Unavailable}
        {recoveryAppId}
      />
    {:else if onboarding && vault.deviceProtectionStatus === DeviceProtectionStatus.Loading}
      <p role="status">{vault.t(I18N_KEYS.CommonLoading)}</p>
    {:else if onboarding && vault.deviceProtectionStatus === DeviceProtectionStatus.Unlocked}
      <p role="status">{vault.t(I18N_KEYS.FirstRunProtectionReady)}</p>
    {/if}

    {#if vault.errorMsg}
      <p
        class="text-center text-sm text-destructive"
        role="alert"
        data-testid="device-protection-error"
      >
        {vault.errorMsg}
      </p>
    {/if}
  </CardContent>
</Card>

<style>
  .create-workflow > :global(.device-setup-secondary.enroll-disclosure) {
    width: 100%;
    padding-inline: 0.8rem;
    border: 1px solid var(--input);
    text-decoration: none;
    justify-content: space-between;
    margin-top: 0.25rem;
  }
  .create-workflow > :global(.enroll-disclosure[aria-expanded='true']) :global(svg) {
    transform: rotate(180deg);
  }
  .passkey-choices {
    display: grid;
    width: 100%;
    margin: 1.25rem 0 0;
    gap: 0.75rem;
  }
  .passkey-choices :global(.choice-card) {
    display: grid;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--card);
    color: var(--foreground);
    overflow: hidden;
    transition: border-color 120ms, background-color 120ms;
  }
  .passkey-choices .create-card {
    border-color: color-mix(in oklab, var(--primary) 55%, var(--border));
  }
  .passkey-choices .create-card:has(:global(.choice-main:hover:enabled)) {
    border-color: var(--primary);
  }
  .passkey-choices :global(.choice-main) {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.875rem;
    width: 100%;
    padding: 1rem;
    background: transparent;
    color: inherit;
    text-align: start;
  }
  .passkey-choices :global(.choice-main:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: -2px;
  }
  .passkey-choices :global(.choice-main:disabled) {
    opacity: 0.55;
  }
  .choice-icon {
    display: grid;
    place-items: center;
    width: 2.75rem;
    height: 2.75rem;
    border-radius: var(--radius);
    background: var(--primary);
    color: var(--primary-foreground);
  }
  .choice-text {
    display: grid;
    gap: 0.2rem;
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .choice-text strong {
    color: var(--foreground);
    font-size: 1rem;
    font-weight: 600;
  }
  .passkey-choices :global(.choice-main) :global(.choice-chevron) {
    color: var(--muted-foreground);
    transition: transform 120ms, color 120ms;
  }
  .passkey-choices :global(.choice-main:hover:enabled) :global(.choice-chevron) {
    color: var(--foreground);
    transform: translateX(2px);
  }
  .create-footer {
    padding: 0.5rem 1rem 0.625rem;
    border-top: 1px solid var(--border);
  }
  .create-footer > :global(.passkey-options) {
    display: inline-flex;
    align-items: center;
    gap: 0.25rem;
    color: var(--muted-foreground);
    font-size: 0.8125rem;
  }
  .create-footer > :global(.passkey-options:hover:enabled) {
    color: var(--foreground);
  }
  .create-footer > :global(.passkey-options:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .create-footer > :global(.passkey-options[aria-expanded='true']) :global(svg) {
    transform: rotate(180deg);
  }
  .passkey-choices :global(.existing-card) {
    gap: 0.75rem;
    padding: 0.625rem 1rem;
    background: transparent;
  }
  .passkey-choices :global(.existing-card:hover:enabled) {
    border-color: var(--muted-foreground);
    background: var(--accent);
  }
  .passkey-choices :global(.existing-card) :global(.choice-icon) {
    width: 2.25rem;
    height: 2.25rem;
    background: var(--muted);
    color: var(--foreground);
  }
  .passkey-choices :global(.existing-card) :global(.choice-text strong) {
    font-size: 0.9375rem;
  }
  .passkey-choices :global(.existing-card) :global(.choice-text) {
    font-size: 0.75rem;
  }
</style>
