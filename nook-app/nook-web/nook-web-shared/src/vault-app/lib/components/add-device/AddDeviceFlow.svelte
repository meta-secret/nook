<!--
Adding a device: a focused page outside keyring management. A hero names
it, leads back to the keyrings hub, and draws this device, the cloud copy
and the new device; a progress bar counts cloud copy and invite; one card
holds the stage at hand. The invite carries the vault keys, so once it is
out the new device joins by itself: nothing here waits for it.
Every place that offers "Add a device" opens this.
-->
<script lang="ts">
  import { WelcomeHeader } from '$lib/components/app/welcome-header.svelte'
  import { ArrowRight, Cloud, CloudOff, KeyRound, ShieldCheck } from '@lucide/svelte'
  import { onMount, tick, type ComponentProps } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import OnboardDevice from '$lib/components/OnboardDevice.svelte'
  import KeyringStandingNotices from '$lib/components/keyring-control/KeyringStandingNotices.svelte'
  import { KeyringStandingPresentation } from '$lib/components/keyring-control/keyring-standing'
  import BackButton from '$lib/components/workspace/BackButton.svelte'
  import StepProgress from '$lib/components/login/StepProgress.svelte'
  import { Button } from '$lib/components/ui/button'
  import { CipherField, scramble } from '$lib/components/ui/cipher'
  import { localizeProviderLabel } from '$lib/auth/providers'
  import { enrollmentBrowser } from '$lib/enrollment/code'
  import type { VaultState } from '$lib/vault.svelte'
  import { focusHeadingOnEntry } from '$lib/components/login/focus-after-render'
  import { SetupCloudService } from '$lib/components/login/setup-cloud-service'
  import { DeviceJoinMounts } from './device-join-mounts'
  import DeviceSetupVaultCopy from '$lib/components/login/DeviceSetupVaultCopy.svelte'
  import SetupDockBack from '$lib/components/login/SetupDockBack.svelte'
  import DeviceSetupGuide from '$lib/components/login/DeviceSetupGuide.svelte'
  import PairingDiagram from './PairingDiagram.svelte'
  import { PairingProgress, PairingStage } from './pairing-stage'
  import { S3KeyFormRequests } from '$lib/vault/s3-key-form-request'

  type OnboardDeviceProps = ComponentProps<typeof OnboardDevice>

  let {
    vault,
    keyringName,
    keyringId,
    vaultName,
    onBack,
    onOpenVault,
    backLabel,
    onOpenSync,
    onBackToCloud,
    onCloudStep,
    skipLabel,
    selectedCloud = '',
    deviceCount = 0,
    preferredMountId,
    onManageAccounts,
  }: {
    vault: VaultState
    keyringName: string
    /** An explicitly selected and unlocked keyring, independently of any open vault. */
    keyringId?: string
    /** Open vault shown in the guided setup. Keyring-only and Sentinel flows use their own frame. */
    vaultName?: string
    /** Leave the flow for the page it was opened from. */
    onBack: () => void
    onOpenVault?: () => void
    backLabel?: string
    /** Add a sync provider so the keyring has a cloud copy. */
    onOpenSync: () => void
    onBackToCloud?: () => void
    /** Leave this guided invite for the cloud step it followed. */
    onCloudStep?: () => void
    /** Only setup offers an immediate exit to its existing Done destination. */
    skipLabel?: string
    selectedCloud?: string
    deviceCount?: number
    preferredMountId?: string
    /** Authorize another account on a sync provider. */
    onManageAccounts: () => void
  } = $props()

  let preparing = $state(false)
  // Issuance and cleanup both advance this revision. Navigation never
  // retains a second reference to the invitation or its words.
  let stepsRevision = $state<number | false>(false)
  const privateDrive = $derived(Boolean(vault.issuedEnrollment && vault.issuedEnrollment.driveAccount))
  const joinSteps = $derived(privateDrive && stepsRevision === vault.enrollmentIssueRevision)

  async function showJoinSteps(): Promise<void> {
    stepsRevision = vault.enrollmentIssueRevision
    await tick()
    const back = surface?.querySelector<HTMLElement>('[data-testid="drive-join-back"]')
    if (!back?.getBoundingClientRect().height) return
    const options: ScrollIntoViewOptions = { block: 'nearest' }
    back.scrollIntoView(options)
  }

  async function backToInvite(): Promise<void> {
    stepsRevision = false
    await tick()
    surface?.querySelector<HTMLElement>('[data-testid="drive-show-join-steps"]')?.focus()
  }
  let surface: HTMLElement
  const guideLabel = $derived(keyringId ? keyringName : vaultName)
  const header = WelcomeHeader.current()
  const guided = $derived(typeof guideLabel === 'string')
  const returnLabel = $derived(
    backLabel || vault.t(I18N_KEYS.WorkspaceBackToIdentities),
  )
  const guidedMount = $derived(Boolean(onBackToCloud || keyringId))
  const control = $derived(vault.keyringControl)
  const snapshot = $derived(control.snapshot)
  const standing = $derived(new KeyringStandingPresentation(snapshot))
  const isBusy = $derived(
    control.busy || vault.isSaving || vault.isVerifying || vault.isInviteBusy,
  )
  const joinMounts = $derived.by(() => {
    const mountRequest: ConstructorParameters<typeof DeviceJoinMounts>[0] = {
      mounts: control.mounts,
      replication: vault.vaultArchitecture.replication_type,
    }
    return new DeviceJoinMounts(mountRequest).compatible
  })
  const invitationMounts = $derived(
    preferredMountId
      ? joinMounts.filter((mount) => mount.id === preferredMountId)
      : joinMounts,
  )
  const connected = $derived.by(() => {
    const [mount] = invitationMounts
    return (
      invitationMounts.length === 1 &&
      !!mount &&
      SetupCloudService.syncedBrand(mount)
    )
  })
  const driveAccountFirst = $derived(
    guidedMount &&
      invitationMounts.some(
        ({ provider }) =>
          provider.type === 'oauth-file' && provider.preset === 'google-drive',
      ),
  )
  const progress = $derived.by(() => {
    const facts: ConstructorParameters<typeof PairingProgress>[0] = {
      member: standing.isMember(),
      cloudReady: invitationMounts.length > 0,
      inviteReady: vault.enrollmentCode !== '',
    }
    return new PairingProgress(facts)
  })
  const stage = $derived(progress.stage)
  const showSkip = $derived(skipLabel && stage === PairingStage.Invite)
  const steps = $derived([
    vault.t(I18N_KEYS.AddDeviceProgressCloud),
    vault.t(I18N_KEYS.AddDeviceProgressInvite),
  ])
  const cloudCaption = $derived.by(() => {
    if (!selectedCloud) return vault.t(I18N_KEYS.FirstRunGuideDeviceCaption)
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.FirstRunGuideSyncsThrough,
      replacements: { cloud: selectedCloud },
    }
    return vault.t(request)
  })
  const providerLabel = $derived.by(() => {
    const [mount] = joinMounts
    if (!mount) return ''
    const labelRequest: Parameters<typeof localizeProviderLabel>[0] = {
      label: mount.label,
      t: vault.t,
    }
    return localizeProviderLabel(labelRequest)
  })

  /** Why the key in use cannot invite: this browser's key has not joined
   * the keyring. */
  const notMember = $derived.by(() => {
    const notMemberRequest: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.AddDeviceNotMemberBrowser,
      replacements: { identity: keyringName },
    }
    return vault.t(notMemberRequest)
  })
  const manualJoin = $derived.by(() => {
    const appUrl = enrollmentBrowser
      .getEnrollmentLinkBase()
      .replace(/^https?:\/\//, '')
      .replace(/\/$/, '')
    const manualRequest: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.AddDeviceJoinManual,
      replacements: { url: appUrl },
    }
    return vault.t(manualRequest)
  })

  async function prepare(): Promise<void> {
    preparing = true
    await tick()
    surface
      .querySelector<HTMLElement>('[data-testid="onboard-settings-heading"]')
      ?.focus()
  }

  function leave(destination: () => void): void {
    vault.clearEnrollmentCode()
    destination()
  }

  function addS3Key(providerId: string): void {
    vault.s3KeyFormRequest = S3KeyFormRequests.open(providerId)
    leave(onManageAccounts)
  }

  function reportFailure(translationKey: Parameters<typeof vault.t>[0]) {
    vault.errorMsg = vault.t(translationKey)
  }

  onMount(() => {
    if (keyringId || driveAccountFirst) {
      const heading = surface.querySelector<HTMLElement>(
        '[data-testid="onboard-settings-heading"]',
      )
      if (heading) focusHeadingOnEntry(heading)
    }
    if (!keyringId) {
      void control.followOpenVault().then((refreshed) => {
        if (refreshed.isErr()) reportFailure(refreshed.error.translationKey)
      })
    }
    return () => {
      // The embedded hub owns teardown across its in-place cloud editor.
      if (!onBackToCloud) vault.clearEnrollmentCode()
    }
  })
</script>

{#snippet cloudBack(back: () => void)}
  <SetupDockBack
    label={vault.t(I18N_KEYS.CommonBack)}
    testId="setup-back-to-cloud"
    disabled={isBusy}
    onBack={back}
  />
{/snippet}

{#snippet joinBack()}
  <SetupDockBack
    label={vault.t(I18N_KEYS.CommonBack)}
    testId="drive-join-back"
    onBack={backToInvite}
  />
{/snippet}

{#snippet done()}
  {#if privateDrive && !joinSteps}
    <Button
      type="button"
      class="device-setup-primary h-auto min-h-11 whitespace-normal"
      data-testid="drive-show-join-steps"
      onclick={showJoinSteps}
    >
      {vault.t(I18N_KEYS.AddDeviceDriveShowSteps)}
      <ArrowRight size={16} aria-hidden="true" />
    </Button>
  {:else if joinSteps && onOpenVault}
    <Button
      type="button"
      class="device-setup-primary h-auto min-h-11 w-full whitespace-normal"
      data-testid="add-device-done"
      onclick={() => leave(onOpenVault)}
    >
      {vault.t(I18N_KEYS.AddDeviceDriveOpenVault)}
    </Button>
  {:else}
    <Button
      type="button"
      variant={guidedMount ? 'ghost' : 'default'}
      class={guidedMount
        ? 'device-setup-primary min-h-11 px-6'
        : 'device-setup-secondary nk-go h-11 justify-self-start px-5'}
      data-testid="add-device-done"
      onclick={() => leave(onBack)}
    >
      {vault.t(I18N_KEYS.AddDeviceDone)}
    </Button>
  {/if}
{/snippet}

{#snippet legacyHeader()}
  <header class="nk-frame-tab nk-hero relative">
    <CipherField class="nk-hero-cipher" />
    <div
      class="relative grid gap-5 lg:grid-cols-[minmax(0,1fr)_auto] lg:items-center lg:gap-8"
    >
      <div class="flex min-w-0 items-start gap-4">
        {#if joinSteps}
          {@render joinBack()}
        {:else}
          <BackButton
            label={returnLabel}
            testId="add-device-back"
            {onBack}
          />
        {/if}
        <div class="min-w-0">
          <p class="nk-eyebrow nk-lockup lg:whitespace-nowrap">
            <ShieldCheck class="size-3.5 text-success" aria-hidden="true" />
            {vault.t(I18N_KEYS.AddDeviceEyebrow)}<span
              class="nk-caret"
              aria-hidden="true"
            ></span>
          </p>
          {#key vault.locale}
            <h1
              class="mt-2.5 text-[clamp(1.875rem,4.5vw,2.75rem)] leading-[1.05] font-light tracking-[-0.045em] text-foreground"
              use:scramble
            >
              {vault.t(I18N_KEYS.AddDeviceTitle)}
            </h1>
          {/key}
        </div>
      </div>
      <div class="w-full max-w-sm lg:w-80">
        <PairingDiagram {vault} {stage} {providerLabel} />
      </div>
    </div>
  </header>

  <StepProgress {steps} current={progress.step} testId="add-device-progress" />
{/snippet}

{#snippet actions()}
  <KeyringStandingNotices {vault} />

  {#if vault.errorMsg}
    <p
      class="nk-banner nk-banner-destructive p-3 text-sm text-pretty text-foreground"
      role="alert"
      data-testid="add-device-error"
    >
      {vault.errorMsg}
    </p>
  {/if}

  {#if snapshot !== false && !standing.isRevoked()}
    <div
      class={guided ? 'grid gap-4' : 'nk-frame-sheet p-5 sm:p-8'}
      data-testid="add-device-stage"
      data-stage={stage}
    >
      {#if stage === PairingStage.Cloud}
        <div class="grid gap-6" data-testid="onboard-no-keyring-mount">
          <div
            class="grid gap-5 sm:grid-cols-[auto_minmax(0,1fr)] sm:items-start"
          >
            <span class={guided ? 'text-foreground' : 'nk-pair-node'} data-state="missing">
              <CloudOff class="size-6" aria-hidden="true" />
            </span>
            <div class="grid gap-2">
              <h2 class="text-xl font-semibold tracking-tight text-foreground">
                {vault.t(I18N_KEYS.AddDeviceCloudTitle)}
              </h2>
              <p class="max-w-[56ch] text-sm text-pretty text-muted-foreground">
                {vault.t(I18N_KEYS.AddDeviceCloudMissing)}
              </p>
            </div>
          </div>
          <Button
            type="button"
            class={guided ? 'min-h-12 w-full whitespace-normal' : 'nk-go h-11 justify-self-start px-5'}
            data-testid="onboard-open-sync-btn"
            onclick={onOpenSync}
          >
            <Cloud class="size-4" />
            {vault.t(I18N_KEYS.AddDeviceCloudAction)}
          </Button>
        </div>
      {:else if stage === PairingStage.NotMember}
        <div class="grid gap-6" data-testid="add-device-not-member">
          <div
            class="grid gap-5 sm:grid-cols-[auto_minmax(0,1fr)] sm:items-start"
          >
            <span class={guided ? 'text-foreground' : 'nk-pair-node'} data-state="missing">
              <KeyRound class="size-6" aria-hidden="true" />
            </span>
            <div class="grid gap-2">
              <h2 class="text-xl font-semibold tracking-tight text-foreground">
                {vault.t(I18N_KEYS.AddDeviceNotMemberTitle)}
              </h2>
              <p class="max-w-[56ch] text-sm text-pretty text-muted-foreground">
                {notMember}
              </p>
            </div>
          </div>
        </div>
      {:else if onBackToCloud && guideLabel && !preparing && !driveAccountFirst && stage === PairingStage.Invite}
        <div class="setup-dock-row">
          <div class="setup-dock-context">
            <DeviceSetupVaultCopy
              {vault}
              vaultName={guideLabel}
              caption={cloudCaption}
            />
          </div>
          <div class="setup-dock-controls">
            <Button
              type="button"
              class="nk-steel device-setup-primary min-h-11"
              disabled={isBusy}
              data-testid="setup-prepare-invite"
              onclick={prepare}
            >
              {vault.t(I18N_KEYS.FirstRunGuideAddDevice)}
            </Button>
          </div>
        </div>
      {:else}
        <OnboardDevice
          {vault}
          mounts={invitationMounts}
          {...guidedMount && guideLabel ? { setupLabel: guideLabel } : {}}
          singleMount={Boolean(preferredMountId)}
          {isBusy}
          {manualJoin}
          {joinSteps}
          {done}
          onIssueCode={(
            issueRequest: Parameters<OnboardDeviceProps['onIssueCode']>[0],
          ) => vault.issueEnrollmentCode(issueRequest)}
          onClearCode={() => vault.clearEnrollmentCode()}
          onAddS3Key={addS3Key}
        />
      {/if}
    </div>
  {/if}
{/snippet}

<section
  bind:this={surface}
  class:setup-page={guided && snapshot === false}
  {@attach guided && snapshot === false ? header?.attach : () => {}}
  class="mx-auto grid w-full max-w-4xl grid-cols-[minmax(0,1fr)] gap-6 {guided || guidedMount
    ? ''
    : 'py-4 sm:py-8'}"
  data-testid="add-device-page"
>
  {#if guided && snapshot === false}
    <SetupDockBack
      label={vault.t(I18N_KEYS.CommonBack)}
      testId="add-device-back"
      disabled={isBusy}
      {onBack}
    />
    <h2 class="text-xl font-semibold">{vault.t(I18N_KEYS.AddDeviceTitle)}</h2>
    {#if vault.errorMsg}
      {@render actions()}
    {:else}
      <p role="status">
        {vault.t(
          keyringId
            ? I18N_KEYS.CloudInventoryPreparingInvite
            : I18N_KEYS.CommonLoading,
        )}
      </p>
    {/if}
  {:else if guided}
    <DeviceSetupGuide
      {vault}
      {selectedCloud}
      {connected}
      {deviceCount}
      inviteReady={stage === PairingStage.Issued}
      step={stage === PairingStage.Cloud ? 2 : 3}
    >
      {#snippet navigation()}
        {#if joinSteps}
          {@render joinBack()}
        {:else if onBackToCloud}
          {@render cloudBack(onBackToCloud)}
        {:else if onCloudStep}
          {@render cloudBack(onCloudStep)}
        {:else if !showSkip}
          <SetupDockBack
            label={vault.t(I18N_KEYS.CommonBack)}
            testId="add-device-back"
            disabled={isBusy}
            {onBack}
          />
        {/if}
        {#if showSkip}
          <Button
            variant="setup-secondary"
            class="setup-skip"
            data-testid="add-device-skip"
            disabled={isBusy}
            onclick={() => leave(onBack)}
          >
            {skipLabel}
            <ArrowRight aria-hidden="true" size={15} />
          </Button>
        {/if}
      {/snippet}
      <div class="grid w-full min-w-0 gap-4">
        {@render actions()}
      </div>
    </DeviceSetupGuide>
  {:else}
    {@render legacyHeader()}
    {@render actions()}
  {/if}
</section>
