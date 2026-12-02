<script lang="ts">
  import { onDestroy } from 'svelte'
  import type { GoogleDriveAccess } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { googleOAuthSession } from '$lib/auth/google/oauth'
  import { OAuthFailure, OAuthFailureKind } from '$lib/auth/oauth-failure'
  import { ReceiverConnectionPhase } from './receiver-stage'
  import ReceiverConnectionStatus from './ReceiverConnectionStatus.svelte'
  import { Button } from '$lib/components/ui/button'
  import ICloudEnrollmentAuth from '$lib/components/login/ICloudEnrollmentAuth.svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import { EnrollmentGrantAccounts } from '$lib/vault/enrollment-grant-access'
  import {
    EnrollmentCloudAccess,
    type EnrollmentCloud,
  } from './enrollment-presentation'

  let {
    vault,
    clouds,
    disabled = false,
    hasKey = false,
    onContinue,
  }: {
    vault: VaultState
    clouds: readonly EnrollmentCloud[]
    disabled?: boolean
    hasKey?: boolean
    onContinue: (drive?: GoogleDriveAccess) => void | Promise<void>
  } = $props()
  const grant = $derived(
    !hasKey &&
      !clouds.some(
        (cloud) => cloud.access === EnrollmentCloudAccess.Included,
      ) &&
      clouds.find((cloud) => cloud.access === EnrollmentCloudAccess.Shared),
  )
  const drive = $derived(
    grant &&
      grant.kind.type === 'oauth-file' &&
      grant.kind.preset === 'google-drive' &&
      grant,
  )
  const apple = $derived(
    grant && grant.kind.type === 'oauth-file' && grant.kind.preset === 'icloud',
  )
  const cloud = $derived(
    grant ||
      clouds.find((cloud) => cloud.access === EnrollmentCloudAccess.Included) ||
      clouds[0],
  )
  const service = $derived.by(() => {
    if (!cloud) return ''
    switch (cloud.kind.type) {
      case 'oauth-file':
        return vault.t(
          cloud.kind.preset === 'icloud'
            ? I18N_KEYS.ProviderPickerIcloud
            : I18N_KEYS.ProviderPickerGoogleDrive,
        )
      case 'github':
        return vault.t(I18N_KEYS.ProviderPickerGithub)
      case 's3':
        return vault.t(I18N_KEYS.FirstRunGuideS3Brand)
      case 'local':
      case 'local-folder':
        return ''
    }
  })
  const caption = $derived.by(() => {
    if (!grant || !grant.account) return ''
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.ReceiverUseAccount,
      replacements: { account: grant.account, cloud: service },
    }
    return vault.t(request)
  })
  let phase = $state<ReceiverConnectionPhase>(ReceiverConnectionPhase.Idle)
  const pending = $derived(phase !== ReceiverConnectionPhase.Idle)
  const status = $derived.by(() => {
    switch (phase) {
      case ReceiverConnectionPhase.SignIn:
        return I18N_KEYS.ReceiverWaitingGoogle
      case ReceiverConnectionPhase.CheckAccount:
        return I18N_KEYS.ReceiverCheckingGoogle
      case ReceiverConnectionPhase.Connect:
        return I18N_KEYS.ReceiverConnecting
      case ReceiverConnectionPhase.Idle:
        if (vault.isInviteBusy) return I18N_KEYS.ReceiverConnecting
        return drive && !prepared && !errorKey
          ? I18N_KEYS.ReceiverPreparingGoogle
          : false
    }
  })
  let prepared = $state(false)
  let attempt = $state(0)
  let errorKey = $state('')
  let mounted = true
  onDestroy(() => {
    mounted = false
  })

  $effect(() => {
    void attempt
    prepared = false
    errorKey = ''
    if (!drive) return
    let active = true
    void googleOAuthSession.initGoogleSharedDriveAuth().then((result) => {
      if (!active) return
      if (result.isErr()) errorKey = result.error.translationKey
      else prepared = true
    })
    return () => {
      active = false
    }
  })

  let lastJoinError = ''

  function clearAttemptError(): void {
    errorKey = ''
    if (lastJoinError && vault.errorMsg === lastJoinError) vault.errorMsg = ''
    lastJoinError = ''
  }

  function currentAttempt(): () => boolean {
    const choice = cloud
    const activeGrant = grant
    const epoch = vault.sessionEpoch
    const revision = vault.enrollmentJoinRevision
    return () =>
      mounted &&
      cloud === choice &&
      grant === activeGrant &&
      vault.sessionEpoch === epoch &&
      vault.enrollmentJoinRevision === revision
  }

  async function connect(access?: GoogleDriveAccess): Promise<void> {
    const current = currentAttempt()
    clearAttemptError()
    const previousError = vault.errorMsg
    phase = ReceiverConnectionPhase.Connect
    try {
      await onContinue(access)
      if (current() && vault.errorMsg !== previousError)
        lastJoinError = vault.errorMsg
    } catch {
      if (current()) errorKey = I18N_KEYS.ProviderIdentitiesFinishJoinFailed
    } finally {
      if (mounted) phase = ReceiverConnectionPhase.Idle
    }
  }

  function submit(): void {
    if (!disabled && !pending) void connect()
  }

  async function signIn() {
    if (!drive || !drive.account || !prepared || pending || disabled) return
    const current = currentAttempt()
    clearAttemptError()
    phase = ReceiverConnectionPhase.SignIn
    try {
      const request: Parameters<typeof EnrollmentGrantAccounts.authorizeDrive>[0] = {
        account: drive.account,
        onChecking: () => {
          if (current()) phase = ReceiverConnectionPhase.CheckAccount
        },
      }
      const result = await EnrollmentGrantAccounts.authorizeDrive(request)
      if (!current()) return
      if (result.isErr()) {
        const failure = result.error
        if (
          failure instanceof OAuthFailure &&
          failure.kind === OAuthFailureKind.GooglePopupBlocked
        )
          errorKey = I18N_KEYS.JoinGooglePopupBlocked
        else if (
          failure instanceof OAuthFailure &&
          failure.kind === OAuthFailureKind.GoogleCancelled
        )
          errorKey = I18N_KEYS.JoinGoogleCancelled
        else errorKey = failure.translationKey
      } else await connect(result.value)
    } catch {
      if (current()) errorKey = I18N_KEYS.ProviderSetupGoogleSignInRetry
    } finally {
      if (mounted) phase = ReceiverConnectionPhase.Idle
    }
  }
</script>

<div class="setup-dock-row">
  {#if service}<div class="setup-dock-context">
      <h2>{service}</h2>
      {#if caption}<p data-testid="join-cloud-account">{caption}</p>{/if}
    </div>{/if}
  <div class="setup-dock-controls">
    {#if apple}<ICloudEnrollmentAuth {vault} allowSwitch />{/if}
    {#if drive}
      <Button
        type="button"
        class="device-setup-primary"
        disabled={disabled || pending || !prepared}
        onclick={signIn}
        data-testid="join-google-sign-in"
      >
        {vault.t(I18N_KEYS.ProviderSetupSignInWithGoogle)}
      </Button>
      {#if errorKey && !prepared}
        <Button
          type="button"
          variant="outline"
          class="device-setup-secondary"
          {disabled}
          onclick={() => attempt++}
        >
          {vault.t(I18N_KEYS.LoginIcloudSharedEnrollmentRetry)}
        </Button>
      {/if}
    {/if}
    {#if !drive || drive.saved}
      <Button
        type="button"
        class={drive ? 'device-setup-secondary' : 'device-setup-primary'}
        disabled={disabled || pending}
        onclick={submit}
        data-testid="submit-enrollment-code-btn"
      >
        {vault.t(
          drive && drive.saved
            ? I18N_KEYS.JoinUseSavedAccount
            : I18N_KEYS.JoinSubmit,
        )}
      </Button>
    {/if}
    {#if status}
      <ReceiverConnectionStatus message={vault.t(status)} />
    {/if}
    {#if errorKey}
      <p
        role="alert"
        class="text-sm text-destructive"
        data-testid="join-cloud-error"
      >
        {vault.t(errorKey)}
      </p>
    {/if}
  </div>
</div>
