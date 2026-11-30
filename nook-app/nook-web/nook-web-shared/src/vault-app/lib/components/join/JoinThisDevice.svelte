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
  import PasskeyAuthOverlay from '$lib/components/PasskeyAuthOverlay.svelte'
  import FirstRunBackLink from '$lib/components/login/FirstRunBackLink.svelte'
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
  const joinCode = $derived(
    direct ? code : normalize_enrollment_code(linkInput.trim()),
  )
  const valid = $derived(
    Boolean(joinCode) && EnrollmentPresentation.valid(joinCode),
  )
  const stage = $derived(
    direct && valid
      ? ReceiverStage.ConnectCloud
      : direct || attempted
        ? ReceiverStage.Unavailable
        : ReceiverStage.OpenLink,
  )
  const inputClass =
    'h-10 w-full min-w-0 border border-border bg-card px-3 text-sm text-foreground focus-visible:ring-2 focus-visible:ring-ring'

  $effect.pre(() => {
    const request = vault.inviteKeyRequest
    untrack(() => {
      keyEntries = InviteKeyRequests.blankEntries(request)
    })
  })

  onDestroy(() => {
    if (!vault.receivedEnrollment) {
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
    if (!valid || !vault.deviceProtectionReady || !clouds.length || isVerifying)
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
    vault.enrollmentFromUrlPending = false
    vault.prefillEnrollmentCode = ''
    vault.inviteKeyRequest = InviteKeyRequests.NONE
    vault.errorMsg = ''
    onBack?.()
  }
</script>

<section data-testid="join-this-device">
  <ReceiverSetupGuide {vault} {stage}>
    {#if stage !== ReceiverStage.Unavailable}
      <h2 id="join-route-heading" tabindex="-1" class="sr-only">
        {vault.t(I18N_KEYS.JoinTitle)}
      </h2>
    {/if}
    {#if direct && valid && !vault.deviceProtectionReady}
      <button
        type="button"
        class="device-setup-primary"
        bind:this={protectButton}
        onclick={() => (offerProtection = true)}
        data-testid="receiver-protect-device"
        >{vault.t(I18N_KEYS.FirstRunProtectTitle)}</button
      >
      {#if direct && offerProtection && !vault.isInitializing}
        <PasskeyAuthOverlay {vault} onDismiss={dismissProtection} />
      {/if}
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
          disabled={isVerifying}
        />
        <EnrollmentGrantAccess
          {vault}
          {clouds}
          disabled={isVerifying}
          hasKey={keyEntries.some(InviteKeyRequests.typed)}
          onContinue={connect}
        />
      </div>
    {:else if !direct || valid}
      <form
        class="grid w-full min-w-0 gap-3"
        data-testid="join-form"
        onsubmit={unlock}
      >
        {#if !direct}
          <label for="join-link-input">{vault.t(I18N_KEYS.JoinLinkLabel)}</label
          >
          <input
            id="join-link-input"
            class={inputClass}
            bind:value={linkInput}
            autocomplete="off"
            data-testid="enrollment-code-input"
          />
        {/if}
        {#if direct && valid}
          <label for="join-passphrase-input"
            >{vault.t(I18N_KEYS.JoinPassphraseLabel)}</label
          >
          <input
            id="join-passphrase-input"
            type="password"
            class={inputClass}
            bind:value={passphrase}
            autocomplete="one-time-code"
            data-testid="enrollment-password-input"
          />
        {/if}
        <button
          class="device-setup-primary justify-self-start"
          type="submit"
          disabled={isVerifying ||
            !joinCode ||
            (direct && valid && !passphrase.trim())}
          data-testid="submit-enrollment-code-btn"
          >{vault.t(
            direct && valid
              ? I18N_KEYS.ReceiverUnlockInvite
              : I18N_KEYS.ReceiverOpenLink,
          )}</button
        >
      </form>
    {/if}
    {#if localError}<p role="alert" data-testid="vault-error">
        {localError}
      </p>{/if}
    {#snippet footer()}
      {#if direct && !onBack}
        <button
          type="button"
          disabled={isVerifying}
          onclick={leave}
          data-testid="join-back"
          >{vault.t(I18N_KEYS.ReceiverBackVaults)}</button
        >
      {:else}
        <FirstRunBackLink
          {vault}
          testId="join-back"
          disabled={isVerifying}
          onBack={leave}
        />
      {/if}
    {/snippet}
  </ReceiverSetupGuide>
</section>
