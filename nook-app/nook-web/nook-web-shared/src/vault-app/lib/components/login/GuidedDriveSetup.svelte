<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { getContext, hasContext, tick, type Snippet } from 'svelte'
  import { I18N_KEYS, type I18nKey } from '../../../../generated/i18n-keys'
  import {
    GuidedDriveConsent,
    driveSignInError,
  } from './guided-drive-consent.svelte'
  import { googleOAuthSession } from '$lib/auth/google/oauth'
  import { VaultOAuthActions, type GoogleSignInOptions } from '$lib/vault/oauth'
  import type { VaultState } from '$lib/vault.svelte'
  import SetupCloudMark from './SetupCloudMark.svelte'
  import { SetupCloudBrand } from './setup-cloud-service'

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
  <Button
    variant={signedIn && inventoryContext
      ? 'plain'
      : signedIn
        ? 'setup-secondary'
        : 'setup'}
    class={['disabled:opacity-50', { 'drive-change': signedIn && inventoryContext }]}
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
  </Button>
{/snippet}

<div
  class="grid min-w-0 gap-2"
  data-testid="google-oauth-setup"
  bind:this={controls}
>
  {#if signedIn && inventoryContext}
    <div class="drive-account">
      <span class="drive-logo"
        ><SetupCloudMark brand={SetupCloudBrand.Drive} /></span
      >
      <span class="drive-keyring">
        <strong>{vault.t(I18N_KEYS.ProviderPickerGoogleDrive)}</strong>
        <span data-testid="google-account-status"
          >{account || vault.t(I18N_KEYS.AuthStorageGoogleSignedIn)}</span
        >
      </span>
      {@render signInButton()}
    </div>
    {@render children()}
  {:else if signedIn}
    <p
      class="break-words text-sm text-muted-foreground"
      data-testid="google-account-status"
    >
      {accountStatus}
    </p>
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
  .drive-account {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.75rem;
    padding: 0.75rem 0.875rem;
    background: var(--card);
    border-radius: var(--button-radius-compact);
  }
  @media (width < 26rem) {
    .drive-account {
      grid-template-columns: auto minmax(0, 1fr);
    }
    .drive-account > :global(.drive-change) {
      grid-column: 1 / -1;
    }
  }
  .drive-logo {
    display: grid;
    place-items: center;
    width: 2.25rem;
    height: 2.25rem;
    border-radius: var(--radius);
    background: var(--muted);
  }
  .drive-logo :global(svg) {
    width: 1.25rem;
    height: 1.25rem;
  }
  .drive-keyring {
    display: grid;
    gap: 0.1rem;
    min-width: 0;
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }
  .drive-keyring strong {
    color: var(--foreground);
    font-size: 0.9375rem;
    font-weight: 600;
  }
  .drive-account > :global(.drive-change) {
    min-height: 2.75rem;
    padding: 0.375rem 0.75rem;
    background: var(--card);
    border-radius: var(--button-radius-compact);
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    overflow-wrap: anywhere;
    transition: color 120ms;
  }
  .drive-account > :global(.drive-change:hover:enabled) {
    background: var(--accent);
    color: var(--foreground);
  }
  .drive-account > :global(.drive-change:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
</style>
