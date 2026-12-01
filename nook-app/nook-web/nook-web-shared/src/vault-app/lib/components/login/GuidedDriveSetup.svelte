<script lang="ts">
  import { tick, type Snippet } from 'svelte'
  import { I18N_KEYS, type I18nKey } from '../../../../generated/i18n-keys'
  import { OAuthFailureKind, type OAuthFailure } from '$lib/auth/oauth-failure'
  import { googleOAuthSession } from '$lib/auth/google/oauth'
  import { VaultOAuthActions } from '$lib/vault/oauth'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    signedIn,
    account,
    originSupported,
    busy,
    children,
  }: {
    vault: VaultState
    signedIn: boolean
    account: string
    originSupported: boolean
    busy: boolean
    children: Snippet
  } = $props()
  const available = $derived(
    originSupported && googleOAuthSession.isGoogleOAuthConfigured(),
  )
  const accountStatus = $derived.by(() => {
    if (!account) return vault.t(I18N_KEYS.AuthStorageGoogleSignedIn)
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.ProviderSetupGoogleSignedInAs,
      replacements: { account },
    }
    return vault.t(request)
  })
  let error = $state<I18nKey | ''>('')
  let controls: HTMLDivElement

  function reportFailure(failure: OAuthFailure) {
    if (failure.kind === OAuthFailureKind.GooglePopupBlocked)
      error = I18N_KEYS.JoinGooglePopupBlocked
    else if (failure.kind === OAuthFailureKind.GoogleCancelled)
      error = I18N_KEYS.JoinGoogleCancelled
    else error = I18N_KEYS.ProviderSetupGoogleSignInRetry
  }

  async function signIn() {
    error = ''
    await new VaultOAuthActions(vault).signInWithGoogle(reportFailure)
    await tick()
    if (!error && signedIn)
      controls
        ?.querySelector<HTMLElement>(
          '[data-testid="guided-inventory-title"], [data-testid="connect-provider-btn"]',
        )
        ?.focus()
  }
</script>

<div
  class="grid min-w-0 gap-2"
  data-testid="google-oauth-setup"
  bind:this={controls}
>
  {#if signedIn}
    <p
      class="break-words text-sm text-muted-foreground"
      data-testid="google-account-status"
    >
      {accountStatus}
    </p>
    {@render children()}
  {/if}
  <button
    type="button"
    class={signedIn
      ? 'device-setup-secondary disabled:opacity-50'
      : 'device-setup-primary disabled:opacity-50'}
    data-testid="google-sign-in-btn"
    disabled={busy || vault.googleOAuthBusy || !available}
    onclick={signIn}
  >
    {vault.t(
      vault.googleOAuthBusy
        ? I18N_KEYS.ProviderSetupGoogleSigningIn
        : signedIn
          ? I18N_KEYS.ProviderSetupGoogleChangeAccount
          : I18N_KEYS.ProviderSetupSignInWithGoogle,
    )}
  </button>
  {#if !available}
    <p
      class="text-sm text-muted-foreground"
      data-testid="google-origin-unsupported"
    >
      {vault.t(I18N_KEYS.ProviderSetupGoogleSignInUnavailable)}
    </p>
  {:else if error}
    <p
      class="text-sm text-destructive"
      role="alert"
      data-testid="google-oauth-error"
    >
      {vault.t(error)}
    </p>
  {/if}
</div>
