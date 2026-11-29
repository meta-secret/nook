<script lang="ts">
  import { onDestroy } from 'svelte'
  import type { GoogleDriveAccess } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { googleOAuthSession } from '$lib/auth/google/oauth'
  import { OAuthFailure, OAuthFailureKind } from '$lib/auth/oauth-failure'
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
  let pending = $state(false)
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

  async function signIn() {
    if (!drive || !drive.account || !prepared) return
    const choice = drive
    pending = true
    errorKey = ''
    try {
      const result = await EnrollmentGrantAccounts.authorizeDrive(drive.account)
      if (!mounted || choice !== drive) return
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
      } else await onContinue(result.value)
    } finally {
      if (mounted) pending = false
    }
  }
</script>

<div class="grant-access">
  {#if service}<div class="grant-source">
      <h2>{service}</h2>
      {#if caption}<p data-testid="join-cloud-account">{caption}</p>{/if}
    </div>{/if}
  <div class="grant-actions">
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
        class="device-setup-primary"
        disabled={disabled || pending}
        onclick={() => onContinue()}
        data-testid="submit-enrollment-code-btn"
      >
        {vault.t(
          drive && drive.saved
            ? I18N_KEYS.JoinUseSavedAccount
            : I18N_KEYS.JoinSubmit,
        )}
      </Button>
    {/if}
  </div>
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

<style>
  .grant-access {
    display: flex;
    flex-wrap: wrap;
    gap: 1rem;
    align-items: center;
    width: 100%;
  }
  .grant-source {
    flex: 1 1 10rem;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  h2 {
    font-weight: 600;
  }
  .grant-source p {
    color: var(--setup-quiet);
    font-size: 0.875rem;
  }
  .grant-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    align-items: center;
  }
  [role='alert'] {
    width: 100%;
  }
  @media (max-width: 600px) {
    .grant-actions {
      width: 100%;
    }
  }
</style>
