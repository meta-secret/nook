<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte'
  import { normalize_enrollment_code, type GoogleDriveAccess } from '$app-wasm'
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
  import EnrollmentGrantAccess from './EnrollmentGrantAccess.svelte'
  import {
    EnrollmentPresentation,
    type EnrollmentCloud,
  } from './enrollment-presentation'
  import { ReceiverStage } from './receiver-stage'
  import InviteProviderKeys from './InviteProviderKeys.svelte'

  let {
    vault,
    isVerifying,
    code = '',
    fromLink = false,
    onUseEnrollmentCode,
    onBack,
  }: {
    vault: VaultState
    isVerifying: boolean
    code?: string
    fromLink?: boolean
    onUseEnrollmentCode: (request: EnrollmentCodeUnlock) => void | Promise<void>
    onBack?: () => void
  } = $props()

  let linkInput = $state('')
  let passphrase = $state('')
  let cloudRegion = $state<HTMLElement>()
  let offerProtection = $state(false)
  let protectButton = $state<HTMLButtonElement>()
  let localError = $state('')
  let attempted = $state(false)
  let clouds = $state.raw<readonly EnrollmentCloud[]>([])
  let keyEntries = $state<InviteKeyEntry[]>([])
  const direct = $derived(fromLink || Boolean(code))
  const busy = $derived(isVerifying || vault.isInviteBusy)
  const exitsToVaults = $derived(direct && !onBack && clouds.length === 0)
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

  $effect.pre(() => {
    const request = vault.inviteKeyRequest
    untrack(() => {
      keyEntries = InviteKeyRequests.blankEntries(request)
    })
  })

  onDestroy(() => {
    if (!vault.receivedVaultAccess) {
      vault.enrollmentJoinRevision += 1
      vault.inviteKeyRequest = InviteKeyRequests.NONE
    }
  })

  async function dismissProtection(): Promise<void> {
    offerProtection = false
    await tick()
    protectButton?.focus()
  }

  async function unlock(event: SubmitEvent): Promise<void> {
    event.preventDefault()
    attempted = true
    if (!valid) return
    if (!direct) {
      vault.prefillEnrollmentCode = joinCode
      vault.enrollmentFromUrlPending = true
      return
    }
    if (!vault.deviceProtectionReady || !passphrase.trim()) return
    const request: Parameters<typeof EnrollmentPresentation.open>[0] = {
      code: joinCode,
      password: passphrase,
      providers: vault.providers,
    }
    const details = EnrollmentPresentation.open(request)
    if (details.isErr()) {
      localError = vault.t(details.error.translationKey)
      return
    }
    vault.errorMsg = ''
    localError = ''
    clouds = details.value
    await tick()
    cloudRegion?.focus()
  }

  async function connect(drive?: GoogleDriveAccess): Promise<void> {
    if (!valid || !vault.deviceProtectionReady || !clouds.length || busy)
      return
    const request: EnrollmentCodeUnlock = {
      code: joinCode,
      password: passphrase,
      keys: $state.snapshot(keyEntries),
      ...(drive ? { drive } : {}),
    }
    await onUseEnrollmentCode(request)
  }

  function leave(): void {
    if (busy) return
    vault.enrollmentJoinRevision += 1
    vault.inviteKeyRequest = InviteKeyRequests.NONE
    vault.errorMsg = ''
    if (clouds.length) {
      // The credential entry belongs to this envelope. A new attempt must
      // unlock it again before another grant can be used.
      clouds = []
      keyEntries = []
      passphrase = ''
      localError = ''
      void focusAfterRender('join-passphrase-input')
      return
    }
    vault.enrollmentFromUrlPending = false
    vault.prefillEnrollmentCode = ''
    onBack?.()
  }
</script>

{#snippet back()}
  <SetupDockBack
    label={vault.t(
      exitsToVaults ? I18N_KEYS.ReceiverBackVaults : I18N_KEYS.FirstRunBack,
    )}
    testId="join-back"
    disabled={busy}
    onBack={leave}
  />
{/snippet}

<section data-testid="join-this-device">
  <ReceiverSetupGuide {vault} {stage} fromInvite={direct && valid}>
    {#snippet navigation()}
      {#if direct && valid && !vault.deviceProtectionReady && offerProtection}
        <SetupDockBack
          label={vault.t(I18N_KEYS.FirstRunBack)}
          testId="receiver-cancel-protection"
          disabled={busy}
          onBack={dismissProtection}
        />
      {:else}
        {@render back()}
      {/if}
    {/snippet}
    {#if direct && valid && !vault.deviceProtectionReady}
      <section class="setup-dock-row" aria-labelledby="join-route-heading">
        <div class="setup-dock-context">
          <h2 id="join-route-heading" tabindex="-1">
            {vault.t(
              offerProtection
                ? I18N_KEYS.FirstRunProtectTitle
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
              aria-label={vault.t(I18N_KEYS.FirstRunProtectTitle)}
              tabindex="-1"
            >
              <DeviceProtectionGate
                {vault}
                frame={DeviceProtectionGateFrame.Onboarding}
                creationOnly={false}
                initializeSession={true}
                recoveryAppId={vault.deviceId}
                onBeforeProtectionAction={() => {}}
                onProtectionReady={() => {
                  offerProtection = false
                  void focusAfterRender('join-passphrase-input')
                }}
              />
            </div>
          {:else}
            <button
              type="button"
              class="device-setup-primary"
              bind:this={protectButton}
              disabled={vault.isInitializing}
              onclick={() => {
                offerProtection = true
                void focusAfterRender('receiver-join-protection')
              }}
              data-testid="receiver-protect-device"
              >{vault.t(I18N_KEYS.FirstRunProtectTitle)}</button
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
        <InviteProviderKeys
          {vault}
          bind:entries={keyEntries}
          disabled={busy}
        />
        <EnrollmentGrantAccess
          {vault}
          {clouds}
          disabled={busy}
          hasKey={keyEntries.some(InviteKeyRequests.typed)}
          onContinue={connect}
        />
      </div>
    {:else if !direct || valid}
      <form class="setup-dock-row" data-testid="join-form" onsubmit={unlock}>
        <div class="setup-dock-context">
          <h2 id="join-route-heading" tabindex="-1">
            {vault.t(
              direct ? I18N_KEYS.AddDeviceReceiverOpened : I18N_KEYS.JoinTitle,
            )}
          </h2>
        </div>
        <div class="setup-dock-controls">
          {#if direct}
            <label for="join-passphrase-input"
              >{vault.t(I18N_KEYS.JoinPassphraseLabel)}</label
            >
            <input
              id="join-passphrase-input"
              type="password"
              class="device-setup-input"
              bind:value={passphrase}
              autocomplete="one-time-code"
              data-testid="enrollment-password-input"
            />
          {:else}
            <label for="join-link-input"
              >{vault.t(I18N_KEYS.JoinLinkLabel)}</label
            >
            <input
              id="join-link-input"
              class="device-setup-input"
              bind:value={linkInput}
              autocomplete="off"
              data-testid="enrollment-code-input"
            />
          {/if}
          <button
            class="device-setup-primary"
            type="submit"
            disabled={isVerifying ||
              !joinCode ||
              (direct && valid && !passphrase.trim())}
            data-testid="submit-enrollment-code-btn"
          >
            {vault.t(
              direct && valid
                ? I18N_KEYS.ReceiverUnlockInvite
                : I18N_KEYS.ReceiverOpenLink,
            )}
          </button>
          {#if localError}<p role="alert" data-testid="vault-error">
              {localError}
            </p>{/if}
        </div>
      </form>
    {/if}
  </ReceiverSetupGuide>
</section>
