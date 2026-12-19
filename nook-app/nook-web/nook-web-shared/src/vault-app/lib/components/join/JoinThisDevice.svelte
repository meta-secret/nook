<script lang="ts">
  import { ChevronDown } from '@lucide/svelte'
  import { FormControlFocus } from '$lib/components/ui/form-control-focus.svelte'
  import { Button } from '$lib/components/ui/button'
  import { Input, InputOwnership } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
  import { PaintOpportunity } from '$lib/runtime/paint-opportunity'
  import ReceiverConnectionStatus from './ReceiverConnectionStatus.svelte'
  import { onDestroy, tick, untrack } from 'svelte'
  import {
    DeviceProtectionStatus,
    normalize_enrollment_code,
    type GoogleDriveAccess,
  } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { EnrollmentCodeUnlock } from '$lib/components/login/login-create-vault-chooser-contract'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    InviteKeyRequests,
    type InviteKeyEntry,
  } from '$lib/vault/invite-join-keys'
  import DeviceProtectionGate from '$lib/components/DeviceProtectionGate.svelte'
  import { DeviceProtectionGateFrame } from '$lib/components/device-protection-gate-state'
  import { focusAfterRender } from '$lib/components/login/focus-after-render'
  import SetupDockBack from '$lib/components/login/SetupDockBack.svelte'
  import SetupProtectionPurpose from '$lib/components/login/SetupProtectionPurpose.svelte'
  import ReceiverSetupGuide from './ReceiverSetupGuide.svelte'
  import DriveInviteSignIn from './DriveInviteSignIn.svelte'
  import EnrollmentGrantAccess from './EnrollmentGrantAccess.svelte'
  import {
    EnrollmentPresentation,
    type EnrollmentCloud,
  } from './enrollment-presentation'
  import { ReceiverJoinStep, ReceiverStage } from './receiver-stage'
  import InviteProviderKeys from './InviteProviderKeys.svelte'

  let {
    vault,
    isVerifying,
    code = '',
    fromLink = false,
    publicJoin = false,
    onUseEnrollmentCode,
    onBack,
  }: {
    vault: VaultState
    isVerifying: boolean
    code?: string
    fromLink?: boolean
    publicJoin?: boolean
    onUseEnrollmentCode: (request: EnrollmentCodeUnlock) => void | Promise<void>
    onBack?: () => void
  } = $props()

  let linkInput = $state('')
  let passphrase = $state('')
  let hasDriveWords = $state(false)
  let cloudRegion = $state<HTMLElement>()
  let offerProtection = $state(false)
  let alreadyConfigured = $state(untrack(() => vault.deviceProtectionReady))
  const protectButton = new FormControlFocus<HTMLButtonElement>()
  let localError = $state('')
  let attempted = $state(false)
  let clouds = $state.raw<readonly EnrollmentCloud[]>([])
  let keyEntries = $state<InviteKeyEntry[]>([])
  const direct = $derived(fromLink || Boolean(code))
  const invitation = $derived(
    vault.pendingDriveInvite && vault.pendingDriveInvite.code === code
      ? vault.pendingDriveInvite
      : false,
  )
  let checkingDrive = $state(false)
  const pinProtected = $derived(
    vault.deviceProtectionStatus === DeviceProtectionStatus.DevicePassphrase ||
      (vault.deviceProtectionReady &&
        vault.deviceProtectionLockedStatus !== DeviceProtectionStatus.Passkey),
  )
  const manualWithGoogle = $derived(!direct && !pinProtected)
  const incompatibleProtection = $derived(invitation && pinProtected)
  const phraseEntered = $derived(invitation ? hasDriveWords : Boolean(passphrase.trim()))
  const heading = $derived(
    invitation
      ? I18N_KEYS.LoginEmailInviteTitle
      : direct ? I18N_KEYS.AddDeviceReceiverOpened : I18N_KEYS.JoinTitle,
  )
  const submitLabel = $derived(
    invitation
      ? I18N_KEYS.LoginEmailInviteSubmit
      : direct ? I18N_KEYS.ReceiverUnlockInvite : I18N_KEYS.ReceiverOpenLink,
  )
  let opening = $state(false)
  let mounted = true
  const phraseInput = new FormControlFocus<HTMLInputElement>()
  const linkField = new FormControlFocus<HTMLInputElement>()
  const busy = $derived(checkingDrive || opening || isVerifying || vault.isInviteBusy)
  const joinCode = $derived(
    direct ? code : normalize_enrollment_code(linkInput.trim()),
  )
  const valid = $derived(
    Boolean(joinCode) && EnrollmentPresentation.valid(joinCode),
  )
  const stage = $derived(
    (direct || attempted) && !valid
      ? ReceiverStage.Unavailable
      : ReceiverStage.Connect,
  )
  const joinStep = $derived.by((): ReceiverJoinStep => {
    if (!direct || !valid) return ReceiverJoinStep.Link
    if (!vault.deviceProtectionReady) return ReceiverJoinStep.Protect
    if (clouds.length) return ReceiverJoinStep.Cloud
    return ReceiverJoinStep.Passphrase
  })

  $effect.pre(() => {
    const request = vault.inviteKeyRequest
    untrack(() => {
      keyEntries = InviteKeyRequests.blankEntries(request)
    })
  })

  // Drive words stay in the masked control until submission. Only Rust
  // interprets their separators, including those on older invitations.
  function clearOnDetach(field: HTMLInputElement): () => void {
    return () => {
      field.value = ''
      hasDriveWords = false
    }
  }

  function updateDriveWordsPresence(event: Event): void {
    const field = event.currentTarget
    if (field instanceof HTMLInputElement) {
      hasDriveWords = Boolean(field.value.trim())
    }
  }

  function clearDriveWords(): void {
    const field = phraseInput.ref
    if (invitation && field) field.value = ''
    hasDriveWords = false
  }

  function releaseCredentials(): void {
    clearDriveWords()
    passphrase = ''
    keyEntries = []
  }

  onDestroy(() => {
    mounted = false
    releaseCredentials()
    if (vault.enrollmentHandoffRevision === vault.enrollmentJoinRevision) {
      vault.enrollmentHandoffRevision = false
      return
    }
    vault.enrollmentJoinRevision += 1
    vault.inviteKeyRequest = InviteKeyRequests.NONE
  })

  async function dismissProtection(): Promise<void> {
    offerProtection = false
    await tick()
    protectButton.focus()
  }

  async function unlock(event: SubmitEvent): Promise<void> {
    event.preventDefault()
    if (busy || incompatibleProtection) return
    attempted = true
    if (!valid) {
      await tick()
      if (mounted) linkField.focus()
      return
    }
    const envelope = joinCode
    if (!direct) {
      vault.pendingDriveInvite = false
      vault.prefillEnrollmentCode = envelope
      vault.enrollmentFromUrlPending = true
      await tick()
      if (
        vault.enrollmentFromUrlPending &&
        vault.prefillEnrollmentCode === envelope &&
        document.activeElement === document.body
      ) {
        const nextControl = vault.deviceProtectionReady
          ? 'join-passphrase-input'
          : 'join-protect-device'
        document.getElementById(nextControl)?.focus()
      }
      return
    }
    if (!vault.deviceProtectionReady || !phraseEntered) return
    const selectedInvitation = invitation
    const epoch = vault.sessionEpoch
    const revision = vault.enrollmentJoinRevision
    const current = () =>
      mounted &&
      vault.sessionEpoch === epoch &&
      vault.enrollmentJoinRevision === revision &&
      vault.deviceProtectionReady &&
      invitation === selectedInvitation &&
      joinCode === envelope
    localError = ''
    opening = true
    try {
      await PaintOpportunity.next()
      if (!current()) {
        releaseCredentials()
        return
      }
      if (invitation) {
        const field = phraseInput.ref
        if (!field || !hasDriveWords) return
        const submission: EnrollmentCodeUnlock = {
          code: envelope,
          password: field.value,
          keys: [],
        }
        releaseCredentials()
        await onUseEnrollmentCode(submission)
        if (current() && vault.errorMsg) phraseInput.focus()
        return
      }
      const request: Parameters<typeof EnrollmentPresentation.open>[0] = {
        code: envelope,
        password: passphrase,
        providers: vault.providers,
      }
      const details = EnrollmentPresentation.open(request)
      if (details.isErr()) {
        passphrase = ''
        localError = vault.t(details.error.translationKey)
      } else {
        // Cloud authorization can be retried against this unlocked invite.
        vault.errorMsg = ''
        clouds = details.value
      }
    } finally {
      opening = false
    }
    await tick()
    if (!current()) return
    if (localError) phraseInput.focus()
    else cloudRegion?.focus()
  }

  async function connect(drive?: GoogleDriveAccess): Promise<void> {
    if (!valid || !vault.deviceProtectionReady || !clouds.length || busy) return
    const request: EnrollmentCodeUnlock = {
      code: joinCode,
      password: passphrase,
      keys: $state.snapshot(keyEntries),
      ...(drive ? { drive } : {}),
    }
    const epoch = vault.sessionEpoch
    await onUseEnrollmentCode(request)
    await tick()
    if (
      epoch === vault.sessionEpoch &&
      vault.enrollmentFromUrlPending &&
      !vault.prefillEnrollmentCode &&
      vault.errorMsg &&
      document.activeElement === document.body
    ) {
      document.getElementById('join-unavailable-heading')?.focus()
    }
  }

  function leave(): void {
    if (busy && !checkingDrive) return
    releaseCredentials()
    vault.enrollmentJoinRevision += 1
    vault.inviteKeyRequest = InviteKeyRequests.NONE
    vault.errorMsg = ''
    if (clouds.length) {
      // The credential entry belongs to this envelope. A new attempt must
      // unlock it again before another grant can be used.
      clouds = []
      localError = ''
      void focusAfterRender('join-passphrase-input')
      return
    }
    vault.pendingDriveInvite = false
    vault.enrollmentFromUrlPending = false
    vault.prefillEnrollmentCode = ''
    onBack?.()
  }
</script>

<svelte:document onvisibilitychange={() => {
  if (document.hidden && invitation) clearDriveWords()
}} />

{#snippet back()}
  <SetupDockBack
    label={vault.t(I18N_KEYS.CommonBack)}
    testId="join-back"
    disabled={busy && !checkingDrive}
    onBack={leave}
  />
{/snippet}

<section data-testid="join-this-device">
  <ReceiverSetupGuide
    {vault}
    {stage}
    fromInvite={direct && valid}
    {joinStep}
    driveInvite={Boolean(invitation)}
    pending={busy}
  >
    {#snippet navigation()}
      {#if direct && valid && !vault.deviceProtectionReady && offerProtection}
        <SetupDockBack
          label={vault.t(I18N_KEYS.CommonBack)}
          testId="receiver-cancel-protection"
          disabled={busy}
          onBack={dismissProtection}
        />
      {:else}
        {@render back()}
      {/if}
    {/snippet}
    {#if incompatibleProtection}
      <p role="status">{vault.t(I18N_KEYS.LoginEmailInvitePasskeyRequired)}</p>
    {:else if direct && valid && !vault.deviceProtectionReady}
      <section class="setup-dock-row" aria-labelledby="join-route-heading">
        <div class="setup-dock-context">
          <h2 class="setup-title" id="join-route-heading" tabindex="-1">
            {vault.t(
              offerProtection
                ? I18N_KEYS.ReceiverSetupDevice
                : I18N_KEYS.AddDeviceReceiverOpened,
            )}
          </h2>
          <SetupProtectionPurpose {vault} />
        </div>
        <div class="setup-dock-controls">
          {#if offerProtection && !vault.isInitializing}
            <div
              id="receiver-join-protection"
              role="group"
              aria-label={vault.t(I18N_KEYS.ReceiverSetupDevice)}
              tabindex="-1"
            >
              <DeviceProtectionGate
                {vault}
                frame={invitation
                  ? DeviceProtectionGateFrame.DriveInvitation
                  : DeviceProtectionGateFrame.Invitation}
                creationOnly={false}
                initializeSession={true}
                recoveryAppId={vault.deviceId}
                onBeforeProtectionAction={() => {
                  alreadyConfigured =
                    vault.deviceProtectionStatus === DeviceProtectionStatus.Passkey ||
                    vault.deviceProtectionStatus === DeviceProtectionStatus.DevicePassphrase
                }}
                onProtectionReady={() => {
                  offerProtection = false
                  void focusAfterRender('join-passphrase-input')
                }}
              />
            </div>
          {:else}
            <Button
              variant="setup"
              {@attach protectButton.attach}
              disabled={vault.isInitializing}
              onclick={() => {
                offerProtection = true
                void focusAfterRender('receiver-join-protection')
              }}
              id="join-protect-device"
              data-testid="receiver-protect-device"
              >{vault.t(I18N_KEYS.ReceiverSetupDevice)}</Button
            >
          {/if}
        </div>
      </section>
    {:else if clouds.length}
      <div
        class="grid w-full min-w-0 gap-3"
        bind:this={cloudRegion}
        role="group"
        tabindex="-1"
        aria-label={vault.t(I18N_KEYS.ReceiverSignInCloud)}
        data-testid="receiver-connect-cloud"
      >
        <InviteProviderKeys {vault} bind:entries={keyEntries} disabled={busy} />
        <EnrollmentGrantAccess
          {vault}
          {clouds}
          disabled={busy}
          hasKey={keyEntries.some(InviteKeyRequests.typed)}
          onContinue={connect}
        />
      </div>
    {:else if !direct || valid}
      {#if !direct}
        {#if pinProtected}
          <div class="setup-dock-row">
            <div class="setup-dock-context">
              <h2 class="setup-title" id="join-route-heading" tabindex="-1">{vault.t(I18N_KEYS.LoginEmailInviteTitle)}</h2>
              <p role="status">{vault.t(I18N_KEYS.LoginEmailInvitePasskeyRequired)}</p>
            </div>
          </div>
        {:else}
          <DriveInviteSignIn {vault} disabled={busy} bind:checking={checkingDrive} />
        {/if}
      {/if}
      {#snippet enrollmentForm()}
        <form class="setup-dock-row join-step" data-testid="join-form" onsubmit={unlock}>
          {#if !publicJoin || !manualWithGoogle}
            <div class="setup-dock-context">
              <h2 class:setup-title={direct} id={direct ? 'join-route-heading' : 'manual-invite-heading'} tabindex="-1">
                {vault.t(heading)}
              </h2>
              {#if direct}
                {#if invitation}
                  <p id="drive-words-hint">{vault.t(I18N_KEYS.LoginEmailInviteHint)}</p>
                {:else}
                  <p>{vault.t(I18N_KEYS.JoinPassphraseHint)}</p>
                {/if}
                {#if alreadyConfigured}
                  <p>{vault.t(I18N_KEYS.ReceiverConfiguredDeviceHint)}</p>
                {/if}
              {:else}
                <p>{vault.t(I18N_KEYS.JoinInstruction)}</p>
              {/if}
            </div>
          {/if}
          <div class="setup-dock-controls">
            {#if direct}
              <Label variant="plain" for="join-passphrase-input"
                >{vault.t(invitation ? I18N_KEYS.LoginEmailInvitePassphrase : I18N_KEYS.JoinPassphraseLabel)}</Label
              >
              {#if invitation}
                <Input
                  variant="setup"
                  id="join-passphrase-input"
                  type="password"
                  ownership={InputOwnership.DOM}
                  {@attach phraseInput.attach}
                  {@attach clearOnDetach}
                  readonly={opening}
                  aria-describedby="drive-words-hint"
                  oninput={updateDriveWordsPresence}
                  autocomplete="one-time-code"
                  autocapitalize="none"
                  autocorrect="off"
                  spellcheck={false}
                  enterkeyhint="done"
                  data-testid="enrollment-password-input"
                />
              {:else}
                <Input
                  variant="setup"
                  id="join-passphrase-input"
                  type="password"
                  bind:value={passphrase}
                  {@attach phraseInput.attach}
                  readonly={opening}
                  aria-invalid={Boolean(localError)}
                  {...localError ? { 'aria-describedby': 'join-phrase-error' } : {}}
                  oninput={() => (localError = '')}
                  autocomplete="one-time-code"
                  data-testid="enrollment-password-input"
                />
              {/if}
            {:else}
              <Label variant="plain" for="join-link-input"
                >{vault.t(I18N_KEYS.JoinLinkLabel)}</Label
              >
              <Input
                variant="setup"
                id="join-link-input"
                disabled={checkingDrive}
                bind:value={linkInput}
                {@attach linkField.attach}
                aria-invalid={attempted && !valid}
                {...attempted && !valid
                  ? { 'aria-describedby': 'join-unavailable-hint' }
                  : {}}
                oninput={() => (attempted = false)}
                placeholder={vault.t(I18N_KEYS.JoinLinkPlaceholder)}
                spellcheck="false"
                autocapitalize="none"
                autocomplete="off"
                data-testid="enrollment-code-input"
              />
            {/if}
            <Button
              variant={manualWithGoogle ? 'plain' : 'setup'}
              class={manualWithGoogle
                ? 'join-submit min-h-12 rounded-[var(--button-radius-compact)] border border-input bg-transparent font-medium text-foreground enabled:hover:bg-accent focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring disabled:opacity-50'
                : 'join-submit'}
              type="submit"
              disabled={busy ||
                !joinCode ||
                (direct && valid && !phraseEntered)}
              data-testid="submit-enrollment-code-btn"
            >
              {vault.t(submitLabel)}
            </Button>
            {#if opening}
              <ReceiverConnectionStatus
                message={vault.t(I18N_KEYS.LoginUnlocking)}
                testId="receiver-unlock-status"
              />
            {/if}
            {#if localError}<p
                id="join-phrase-error"
                role="alert"
                data-testid="vault-error"
              >
                {localError}
              </p>{/if}
          </div>
        </form>
      {/snippet}
      {#if publicJoin && manualWithGoogle}
        <details class="manual-link">
          <summary data-testid="join-use-link">
            {vault.t(I18N_KEYS.ReceiverUseInviteLink)}
            <ChevronDown size={16} aria-hidden="true" />
          </summary>
          {@render enrollmentForm()}
        </details>
      {:else}
        {@render enrollmentForm()}
      {/if}
    {/if}
  </ReceiverSetupGuide>
</section>

<style>
  .manual-link summary {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 0.5rem;
    min-height: 48px;
    padding: 0.5rem 0.75rem;
    border: 1px dashed var(--setup-dim);
    border-radius: var(--button-radius-compact);
    text-align: center;
    overflow-wrap: anywhere;
    font-size: 0.9375rem;
    font-weight: 550;
    cursor: pointer;
    list-style: none;
  }
  .manual-link summary::-webkit-details-marker {
    display: none;
  }
  .manual-link summary:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .manual-link[open] summary :global(svg) {
    transform: rotate(180deg);
  }
  .manual-link[open] summary {
    margin-bottom: 0.75rem;
  }

  /* The link and passphrase read like the sender's passphrase field: one
     strong field with a titanium edge, then the step's action at its side. */
  .join-step :global(label) {
    color: var(--setup-quiet);
    font-size: 0.9375rem;
  }
  .join-step :global(.device-setup-input) {
    min-height: 3.25rem;
    padding-inline: 1rem;
    border-inline-start: 2px solid var(--primary);
    background: var(--card);
    font: 1rem var(--font-mono);
  }
  .join-step :global(.device-setup-input::placeholder) {
    color: var(--setup-quiet);
    font-family: var(--font-sans, inherit);
  }
  .join-step :global(.join-submit) {
    justify-self: start;
    min-width: 12rem;
    margin-top: 0.25rem;
    padding-inline: 1.5rem;
  }
  @media (width < 40rem) {
    .join-step :global(.join-submit) {
      width: 100%;
      min-width: 0;
      min-height: 3.25rem;
      white-space: normal;
    }
  }
  .join-step [role='alert'] {
    color: var(--destructive);
    font-size: 0.875rem;
  }
</style>
