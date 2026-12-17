<script lang="ts">
  import { Effect } from 'effect'
  import { onMount } from 'svelte'
  import { discover_drive_invite } from '$app-wasm'
  import {
    GoogleAccountIdentities,
    GoogleAccountIdentityKind,
    GoogleDriveOAuthScope,
    GoogleOAuthPrompt,
    googleOAuthSession,
    type GoogleAccessTokenRequest,
    type GoogleAccountIdentity,
  } from '$lib/auth/google/oauth'
  import { Button } from '$lib/components/ui/button'
  import { focusAfterRender } from '$lib/components/login/focus-after-render'
  import { driveSignInError } from '$lib/components/login/guided-drive-consent.svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    disabled,
    checking = $bindable(false),
  }: {
    vault: VaultState
    disabled: boolean
    checking?: boolean
  } = $props()

  let preparing = $state(false)
  let prepared = $state(false)
  let error = $state('')
  let mounted = false

  // Prepare GIS only on the invitation screen. Consent and the single Drive
  // read belong to the click, never to an effect or a session refresh.
  async function prepare(): Promise<void> {
    preparing = true
    error = ''
    const result = await googleOAuthSession.prepareGoogleVaultFolderAuth()
    if (!mounted) return
    preparing = false
    if (result.isErr()) error = vault.t(driveSignInError(result.error))
    else prepared = true
  }

  onMount(() => {
    mounted = true
    void prepare()
    return () => {
      mounted = false
    }
  })

  async function signIn(): Promise<void> {
    if (preparing || disabled || checking) return
    if (!prepared) return prepare()
    const epoch = vault.sessionEpoch
    const revision = vault.enrollmentJoinRevision
    const current = () =>
      mounted &&
      vault.sessionEpoch === epoch &&
      vault.enrollmentJoinRevision === revision
    checking = true
    error = ''
    const request: GoogleAccessTokenRequest = {
      scope: GoogleDriveOAuthScope.VaultFolder,
      includeGrantedScopes: false,
      prompt: GoogleOAuthPrompt.SelectAccount,
      accountHint: '',
    }
    try {
      await Effect.runPromise(
        Effect.gen(function* () {
          const tokens = yield* Effect.promise(() =>
            googleOAuthSession.requestGoogleAccessToken(request),
          )
          if (!current()) return
          if (tokens.isErr()) {
            error = vault.t(driveSignInError(tokens.error))
            return
          }
          const authorization = tokens.value
          const discovery = yield* Effect.promise(() =>
            discover_drive_invite(authorization.accessToken),
          )
          if (!current()) return
          if (!('code' in discovery)) {
            error = vault.t(I18N_KEYS.LoginEmailInviteMissing)
            return
          }
          const { code } = discovery
          const identity: GoogleAccountIdentity = {
            kind: GoogleAccountIdentityKind.Unavailable,
          }
          // The existing grant join verifies the actual account against the
          // decrypted invitation before it uses or saves this authorization.
          vault.pendingDriveInvite = {
            code,
            drive: {
              authorization,
              account: GoogleAccountIdentities.of(identity),
            },
          }
          vault.prefillEnrollmentCode = code
          vault.enrollmentFromUrlPending = true
          yield* Effect.promise(() =>
            focusAfterRender(
              vault.deviceProtectionReady
                ? 'join-passphrase-input'
                : 'join-protect-device',
            ),
          )
        }),
      )
    } catch {
      if (current()) error = vault.t(I18N_KEYS.LoginEmailInviteLookupFailed)
    } finally {
      if (mounted) checking = false
    }
  }
</script>

<div class="setup-dock-row flex-none content-start">
  <div class="setup-dock-context">
    <h2 class="setup-title" id="join-route-heading" tabindex="-1">
      {vault.t(I18N_KEYS.LoginEmailInviteTitle)}
    </h2>
    <p>{vault.t(I18N_KEYS.LoginEmailInviteSignInHint)}</p>
  </div>
  <div class="setup-dock-controls">
    <Button
      type="button"
      variant="setup"
      disabled={preparing || disabled || checking}
      onclick={signIn}
      data-testid="drive-invite-sign-in"
    >
      {vault.t(
        checking
          ? I18N_KEYS.ProviderSetupGoogleSigningIn
          : I18N_KEYS.ProviderSetupSignInWithGoogle,
      )}
    </Button>
    {#if error}<p class="text-sm text-destructive" role="alert">{error}</p>{/if}
  </div>
</div>
