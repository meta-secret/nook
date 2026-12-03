<script lang="ts">
  import { getContext, hasContext, tick, type Snippet } from 'svelte'
  import { I18N_KEYS, type I18nKey } from '../../../../generated/i18n-keys'
  import {
    GuidedDriveConsent,
    driveSignInError,
  } from './guided-drive-consent.svelte'
  import { googleOAuthSession } from '$lib/auth/google/oauth'
  import { VaultOAuthActions, type GoogleSignInOptions } from '$lib/vault/oauth'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    signedIn,
    account,
    originSupported,
    inventoryContext = false,
    busy,
    children,
  }: {
    vault: VaultState
    signedIn: boolean
    account: string
    originSupported: boolean
    inventoryContext?: boolean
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
  let error = $state<I18nKey | false>(false)
  const guide = hasContext(GuidedDriveConsent)
    ? getContext<GuidedDriveConsent>(GuidedDriveConsent)
    : false
  const failure = $derived(guide ? guide.error : error)
  let controls: HTMLDivElement

  async function signIn() {
    error = false
    if (guide) await guide.signIn()
    else {
      const options: GoogleSignInOptions = {
        reportFailure: (reason) => {
          error = driveSignInError(reason)
        },
      }
      await new VaultOAuthActions(vault).signInWithGoogle(options)
    }
    await tick()
    if (!failure && signedIn)
      controls
        ?.querySelector<HTMLElement>(
          '[data-testid="guided-inventory-title"], [data-testid="connect-provider-btn"]',
        )
        ?.focus()
  }
</script>

{#snippet signInButton()}
  <button
    type="button"
    class={signedIn
      ? 'device-setup-secondary disabled:opacity-50'
      : 'device-setup-primary disabled:opacity-50'}
    data-testid="google-sign-in-btn"
    disabled={busy ||
      vault.googleOAuthBusy ||
      (guide && guide.preparing) ||
      !available}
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
{/snippet}

<div
  class="grid min-w-0 gap-2"
  data-testid="google-oauth-setup"
  bind:this={controls}
>
  {#if signedIn}
    <div class:account-context={inventoryContext}>
      <p
        class="break-words text-sm text-muted-foreground"
        data-testid="google-account-status"
      >
        {accountStatus}
      </p>
      {#if inventoryContext}{@render signInButton()}{/if}
    </div>
    {@render children()}
  {/if}
  {#if !signedIn || !inventoryContext}{@render signInButton()}{/if}
  {#if !available}
    <p
      class="text-sm text-muted-foreground"
      data-testid="google-origin-unsupported"
    >
      {vault.t(I18N_KEYS.ProviderSetupGoogleSignInUnavailable)}
    </p>
  {:else if failure}
    <p
      class="text-sm text-destructive"
      role="alert"
      data-testid="google-oauth-error"
    >
      {vault.t(failure)}
    </p>
  {/if}
</div>

<style>
  .account-context {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 0 0.75rem;
  }
  .account-context p {
    min-width: 0;
    overflow-wrap: anywhere;
  }
</style>
