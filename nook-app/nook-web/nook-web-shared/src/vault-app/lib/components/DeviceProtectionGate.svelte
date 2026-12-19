<script lang="ts">
  import WelcomeProtectionActions from './login/WelcomeProtectionActions.svelte'
  import DevicePassphraseForm from './DevicePassphraseForm.svelte'
  import { FormControlFocus } from '$lib/components/ui/form-control-focus.svelte'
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
    welcome = false,
    openExistingVault,
    returning = false,
    choosingDevicePassphrase = $bindable(false),
    prepareExisting,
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
    welcome?: boolean
    openExistingVault?: Snippet<[savedPasskey?: Snippet]>
    returning?: boolean
    choosingDevicePassphrase?: boolean
    prepareExisting?: () => Promise<deviceProtectionActions.DeviceProtectionActionOutcome>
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
  let restoreDevicePassphraseFocus = $state(false)
  const devicePassphraseUnlock = $derived(!creationOnly && vault.deviceProtectionStatus === DeviceProtectionStatus.DevicePassphrase)
  const devicePassphraseActive = $derived(!driveInvitation && ((needsSetup && choosingDevicePassphrase) || devicePassphraseUnlock))

  // Retry belongs to one welcome screen and session until a new action supersedes it.
  let incompleteEpoch = $state<number | false>(false)
  const registrationIncomplete = $derived(
    incompleteEpoch === vault.sessionEpoch && !vault.errorMsg,
  )
  let mounted = true
  onDestroy(() => { mounted = false })

  function chooseDevicePassphrase(): void {
    incompleteEpoch = false
    vault.dismissError()
    restoreDevicePassphraseFocus = false
    choosingDevicePassphrase = true
  }

  function cancelDevicePassphrase(): void {
    choosingDevicePassphrase = false
    restoreDevicePassphraseFocus = welcome
  }

  function submitDevicePassphrase(request: deviceProtectionActions.DevicePassphraseRequest): Promise<void> {
    return completeProtectionAction(() =>
      new deviceProtectionActions.DeviceProtectionActions(vault).authorizeDevicePassphrase(request),
    )
  }

  const confirmCreation = new FormControlFocus<HTMLButtonElement>()
  const enrollmentId = $props.id()
  let enrolling = $state(false)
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
    incompleteEpoch = false
    restoreDevicePassphraseFocus = false
    onBeforeProtectionAction()
    try {
      const outcome = await action()
      switch (outcome) {
        case deviceProtectionActions.DeviceProtectionActionOutcome.Ready:
          onProtectionReady()
          break
        case deviceProtectionActions.DeviceProtectionActionOutcome.RegistrationIncomplete:
          if (mounted && welcome && firstRunChoices && epoch === vault.sessionEpoch) {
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
      confirmCreation.focus()
    } else {
      chooseCreation.focus()
    }
  }

  type WelcomePasskeyAttempt = {
    action: () => Promise<void>
    control: string
  }
  const welcomeCreation: WelcomePasskeyAttempt = {
    action: createPasskey,
    control: 'device-protection-setup-btn',
  }
  const welcomeReuse: WelcomePasskeyAttempt = {
    action: useExisting,
    control: 'welcome-returning',
  }

  async function welcomePasskey(attempt: WelcomePasskeyAttempt): Promise<void> {
    if (vault.isVerifying || vault.isInitializing) return
    const epoch = vault.sessionEpoch
    await attempt.action()
    await tick()
    if (
      mounted &&
      epoch === vault.sessionEpoch &&
      firstRunChoices &&
      !vault.isVerifying
    ) {
      document.getElementById(attempt.control)?.focus()
    }
  }

  function createPasskey(): Promise<void> {
    return completeProtectionAction(() => {
      const actions = new deviceProtectionActions.DeviceProtectionActions(vault)
      const request: Parameters<typeof actions.setupDeviceProtection>[0] = {
        ...(firstRunChoices && welcome ? { welcomeRegistration: true } : {}),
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
    return completeProtectionAction(() => {
      if (firstRunChoices && welcome && prepareExisting) return prepareExisting()
      const actions = new deviceProtectionActions.DeviceProtectionActions(vault)
      return firstRunChoices
        ? actions.setupLocalDeviceWithPasskey()
        : actions.recoverDeviceProtectionWithPasskey()
    })
  }
</script>

<Card
  class={onboarding
    ? 'onboarding-protection w-full min-w-0 gap-0 border-0 bg-transparent p-0 shadow-none'
    : `w-full gap-4 rounded-none border-0 bg-transparent shadow-none animate-in fade-in duration-300 ${frame === DeviceProtectionGateFrame.Embedded ? 'max-w-md py-0' : 'mx-auto max-w-lg py-5'}`}
  data-frame={frame}
  data-testid="device-protection-gate"
>
  {#if !devicePassphraseActive && !onboarding && frame !== DeviceProtectionGateFrame.Embedded}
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
    {#if devicePassphraseActive}
      {#key vault.sessionEpoch}
        <DevicePassphraseForm
          {vault}
          operation={devicePassphraseUnlock
            ? deviceProtectionActions.DevicePassphraseOperation.Unlock
            : deviceProtectionActions.DevicePassphraseOperation.Enroll}
          initializeSession={initializeSession && !creationOnly}
          onSubmit={submitDevicePassphrase}
          {welcome}
          onCancel={cancelDevicePassphrase}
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
              onclick={useExisting}
            >
              {vault.t(I18N_KEYS.FirstRunGuideUseExistingPasskey)}
            </Button>
          {/snippet}
          {#snippet storageWarning()}
            <p id={enrollmentId + '-warning'} class="text-sm text-muted-foreground">
              {vault.t(I18N_KEYS.ReceiverAddNewDeviceHint)}
            </p>
          {/snippet}
          {#if onboarding}
            {#if firstRunChoices && welcome}
              <WelcomeProtectionActions
                {vault}
                {...openExistingVault ? { openExistingVault } : {}}
                {returning}
                registrationIncomplete={registrationIncomplete && !returning}
                disabled={vault.isVerifying || vault.isInitializing}
                onCreate={() => void welcomePasskey(welcomeCreation)}
                onExisting={() => void welcomePasskey(welcomeReuse)}
                onDevicePassphrase={chooseDevicePassphrase}
                {restoreDevicePassphraseFocus}
              />
            {:else if firstRunChoices}
              {@render firstRunContext?.()}
              <div class="passkey-choices">
                <form
                  class="choice-card"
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
                    aria-describedby={enrollmentId + '-create-hint ' + enrollmentId + '-warning'}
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
                  <div class="create-footer">{@render storageWarning()}</div>
                </form>
                <Button
                  variant="plain"
                  {@attach existingChoice.attach}
                  class="choice-card choice-main"
                  disabled={vault.isVerifying}
                  aria-labelledby={enrollmentId + '-existing'}
                  aria-describedby={enrollmentId + '-existing-hint'}
                  data-testid="device-protection-use-existing-choice"
                  onclick={useExisting}
                >
                  <span class="choice-icon"><KeyRound size={22} aria-hidden="true" /></span>
                  <span class="choice-text">
                    <strong id={enrollmentId + '-existing'}>{vault.t(I18N_KEYS.DeviceProtectionExistingPasskeyAlternativeAction)}</strong>
                    <span id={enrollmentId + '-existing-hint'}>{vault.t(I18N_KEYS.DeviceProtectionFirstRunExistingHint)}</span>
                  </span>
                  <ChevronRight class="choice-chevron" size={16} aria-hidden="true" />
                </Button>
              </div>
            {:else if invited}
              <div class="passkey-choices">
                <Button
                  variant="plain"
                  {@attach addDeviceChoice.attach}
                  class="choice-card choice-main"
                  aria-labelledby={enrollmentId + '-add-label'}
                  aria-describedby={enrollmentId + '-add'}
                  disabled={vault.isVerifying}
                  data-testid="receiver-add-new-device"
                  onclick={addInvitedDevice}
                >
                  <span class="choice-icon"><Plus size={22} aria-hidden="true" /></span>
                  <span class="choice-text">
                    <strong id={enrollmentId + '-add-label'}>{vault.t(I18N_KEYS.ReceiverAddNewDevice)}</strong>
                    <span id={enrollmentId + '-add'}>{vault.t(I18N_KEYS.ReceiverAddNewDeviceHint)}</span>
                  </span>
                  <ChevronRight class="choice-chevron" size={18} aria-hidden="true" />
                </Button>
                <Button
                  variant="plain"
                  {@attach existingChoice.attach}
                  class="choice-card choice-main"
                  aria-labelledby={enrollmentId + '-restore-label'}
                  aria-describedby={enrollmentId + '-restore'}
                  disabled={vault.isVerifying}
                  data-testid="device-protection-use-existing-choice"
                  onclick={useExisting}
                >
                  <span class="choice-icon"><KeyRound size={22} aria-hidden="true" /></span>
                  <span class="choice-text">
                    <strong id={enrollmentId + '-restore-label'}>{vault.t(I18N_KEYS.ReceiverRestoreDevice)}</strong>
                    <span id={enrollmentId + '-restore'}>{vault.t(I18N_KEYS.ReceiverRestoreDeviceHint)}</span>
                  </span>
                  <ChevronRight class="choice-chevron" size={18} aria-hidden="true" />
                </Button>
              </div>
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
                {vault.t(I18N_KEYS.DeviceProtectionNewPasskeyAlternativeAction)}
                <ChevronDown size={16} aria-hidden="true" />
              </Button>
            {/if}
            {#if !firstRunChoices && (enrolling || creationOnly)}
              <form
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
                {#if !invited}{@render storageWarning()}{/if}
                <Button
                  {@attach confirmCreation.attach}
                  aria-describedby={enrollmentId + (invited ? '-add' : '-warning')}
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
            {@render storageWarning()}
            <Button
              class="w-full"
              aria-describedby={enrollmentId + '-warning'}
              disabled={vault.isVerifying}
              data-testid="device-protection-setup-btn"
              onclick={() => void createPasskey()}
            >
              {vault.isVerifying
                ? vault.t(I18N_KEYS.DeviceProtectionAuthorizing)
                : vault.t(I18N_KEYS.DeviceProtectionSetupAction)}
            </Button>
          {/if}
          {#if !driveInvitation && !welcome}
            <Button
              class="w-full whitespace-normal"
              variant="ghost"
              disabled={vault.isVerifying}
              data-testid="device-protection-device-passphrase-choice"
              onclick={chooseDevicePassphrase}
            >
              {vault.t(I18N_KEYS.DeviceProtectionDevicePassphraseChoice)}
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
    min-height: 3rem;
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
    border-radius: var(--button-radius-compact);
    background: var(--recess);
    color: var(--foreground);
    overflow: hidden;
  }
  .passkey-choices :global(.choice-card:has(.choice-main:hover:enabled)),
  .passkey-choices :global(.choice-card.choice-main:hover:enabled) {
    background: var(--accent);
  }
  .passkey-choices :global(.choice-main) {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.75rem;
    width: 100%;
    padding: 1rem;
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
    align-self: start;
    color: var(--muted-foreground);
  }
  .choice-text {
    display: grid;
    gap: 0.25rem;
    color: var(--muted-foreground);
    font-size: 0.875rem;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .choice-text strong {
    color: var(--foreground);
    font-size: 1rem;
    font-weight: 600;
  }
  .passkey-choices :global(.choice-chevron) {
    color: var(--muted-foreground);
  }
  .create-footer {
    padding: 0 1rem 1rem;
  }
</style>
