<!--
The iCloud sign-in an invite kept in iCloud needs. The join screen shows it
only once the join reaches that invite: Apple's control is prepared here,
the person signs in with it, then joins again.
-->
<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { iCloudOAuthSession } from '$lib/auth/icloud/oauth'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    allowSwitch = false,
  }: { vault: VaultState; allowSwitch?: boolean } = $props()

  let attempt = $state(0)
  let prepareError = $state('')

  $effect(() => {
    void attempt
    prepareError = ''
    void iCloudOAuthSession
      .prepareICloudSignInControl()
      .then((prepared) => {
        if (prepared.isErr()) {
          prepareError = vault.t(prepared.error.translationKey)
        }
      })
      .catch(() => {
        prepareError = vault.t(I18N_KEYS.ProviderSetupIcloudSharedSignInFirst)
      })
    return () => iCloudOAuthSession.releaseICloudSignIn()
  })
</script>

<div
  class="min-w-0 space-y-3 rounded-[var(--button-radius-compact)] bg-card p-4"
  data-testid="enrollment-icloud-auth"
>
  <p class="text-sm text-pretty text-muted-foreground">
    {vault.t(I18N_KEYS.LoginIcloudSharedEnrollmentHint)}
  </p>
  <div id="apple-sign-in-button"></div>
  <div id="apple-sign-out-button" class:hidden={!allowSwitch}></div>
  {#if prepareError}
    <p class="text-xs text-destructive">{prepareError}</p>
    <Button
      variant="plain"
      class="min-h-11 text-sm font-medium text-foreground underline underline-offset-4"
      data-testid="enrollment-icloud-auth-retry"
      onclick={() => (attempt += 1)}
    >
      {vault.t(I18N_KEYS.LoginIcloudSharedEnrollmentRetry)}
    </Button>
  {/if}
</div>
